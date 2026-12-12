#!/usr/bin/env bash
# The workflow rules, checked on the parsed YAML of every .github/workflows/*.yml (and *.yaml).
#
#   workflows.test.sh              check .github/workflows (each file must also be byte-identical to
#                                  its copy in fixtures/workflows/good/), then run the self-test
#   workflows.test.sh --dir D      check the workflow files in D only
#   workflows.test.sh --self-test  run the checker over scripts/test/fixtures/workflows/*/ only
#
# Each fixture case is a directory of workflow files and an `expect` file naming the rules that
# must fire for it, exactly (empty for the good case). The checker fails closed: a file that does
# not parse, an empty file, a job with no steps or a key it does not know is a failure (W0).
#
# W0  structure: a regular file (no symlink, no directory), at most 64 KiB, valid UTF-8, nested at
#     most 32 deep, one YAML document; no anchors, aliases, tags, duplicate keys or yes/no/on/off;
#     only known keys at the top, job and step levels; every job has steps. Any error while
#     checking a file (a parser or file-system error, a stack overflow) is a W0 line, never a skip.
# W1  every `uses:` is one of the six pinned `owner/repo@sha # vX.Y.Z` lines, character for character.
# W2  no `run:` contains `${{`; expressions appear only under if/with/env/concurrency/outputs/
#     environment/runs-on.
# W3  every workflow has a top-level `permissions`.
# W4  every job has `runs-on: ubuntu-24.04`. The one exception: ci.yml's job `arm` has
#     `runs-on: ubuntu-24.04-arm` (mldsa44-verify's unranked aarch64 check), and no other job may.
# W5  every actions/checkout has `persist-credentials: false`, except the `ssh-key` steps, which may
#     appear only in comment.yml job comment and accept.yml job record, and only with `ref: main`;
#     those two deploy-key jobs have exactly one checkout step.
# W6  triggers: the key is literally `on`; every trigger is one of the six policy events; the file is
#     one of the six in FILES and its `name` and whole parsed `on:` value (events, types, branches,
#     paths, workflows, crons, dispatch inputs) equal its row exactly (so names are unique, and the
#     privileged jobs below run only on their file's triggers).
# W7  `environment: results` only in comment.yml/comment and accept.yml/record (and `github-pages`
#     only in site.yml/deploy); `secrets` only as those two jobs' checkout `ssh-key`.
# W8  submission.yml (and any pull_request_target workflow): no `secrets`, no `environment`, and no
#     permission other than `contents: read` (plus `actions: read` in its gate job).
# W9  no file contains pull_request.title, pull_request.body, head_commit.message, head.ref, head.label,
#     head_ref, head_branch or workflow_run.display_title, except the exact scalar nodes in
#     TEXT_ALLOWED (the node only: not its line, a flow-mapping neighbour or a comment after it).
#     W9 matches literal text only (lower-cased, ['x'] and [0] read as .x and .0). It does NOT catch
#     toJSON(github.event), format()-built indexes, github.event.commits[*] fields, a script reading
#     $GITHUB_EVENT_PATH, or an `env:` value that a script then uses unquoted.
# W10 actions/checkout never takes `repository:`, and never a ref naming merge_commit_sha or refs/pull/;
#     in a pull_request_target or workflow_run workflow it checks out the default ref or `main` only.
#     The one exception: submission.yml's score job may check out `${{ needs.gate.outputs.base }}`,
#     and only while the gate job's `outputs.base` is `${{ steps.gate.outputs.base }}` and step `gate`
#     runs exactly `scripts/ci/gate.sh`.
# W11 permissions are a mapping of known scopes to read/write/none (never write-all); no top-level
#     write; a job-level write only in the jobs listed in WRITES (site.yml/deploy only while its one
#     step is actions/deploy-pages).
# W12 `continue-on-error` only as `true` on an actions/download-artifact step; never on a job or on a
#     step that runs anything.
# W13 the PR head's values (pull_request.head.*, github.head_ref, workflow_run.head_*,
#     workflow_run.pull_requests[n].head.*) appear only inside an `env:` block.
# W14 action inputs: each pinned action takes only the `with:` keys in INPUTS. download-artifact: a
#     `github-token` only as `${{ github.token }}`. Every download and upload `path` (each line) is a
#     literal of [A-Za-z0-9._-] segments, with no `.`/`..` segment and no expression except a leading
#     `${{ runner.temp }}/`; in the deploy-key jobs a download path must start with it, and there is no
#     upload-artifact step at all (checkout leaves the ssh key in the runner temp dir). setup-node:
#     `package-manager-cache` must be `false` (no cache is restored into or saved from a job)
#     and `node-version` a literal X.Y.Z.
# W15 a workflow_run workflow that holds a deploy-key job: each job in GUARDS has exactly its `if`, and
#     every other job needs a guarded job and has no status-check function (success/always/cancelled/
#     failure) in its `if`, so it is skipped whenever the guard skips.
#
# What this test does NOT promise (no rules are planned for these):
#   - `run:` text without `${{` is never inspected: a script run from $RUNNER_TEMP, or an unquoted
#     $VAR in a run line, passes;
#   - the scripts under scripts/ci/ are out of its sight: what they do with their env is theirs;
#   - site.yml's workflow_run trigger is unguarded by design (it only rebuilds `main`);
#   - W9's limits, above.
set -euo pipefail

HERE=$(CDPATH='' cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
REPO=$(CDPATH='' cd -- "$HERE/../.." && pwd)
FIXTURES="$HERE/fixtures/workflows"

command -v ruby >/dev/null || {
  echo 'workflows.test.sh: ruby is required' >&2
  exit 2
}

CHECKER=$(
  cat <<'RUBY'
require 'yaml'

Encoding.default_external = Encoding::UTF_8
Encoding.default_internal = nil

MAX_BYTES = 65_536
MAX_DEPTH = 32

PINNED = [
  'actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1',
  'actions/upload-artifact@043fb46d1a93c77aae656e7c1c64a875d1fc6a0a # v7.0.1',
  'actions/download-artifact@3e5f45b2cfb9172054b4087a40e8e0b5a5461e7c # v8.0.1',
  'actions/upload-pages-artifact@fc324d3547104276b827a68afc52ff2a11cc49c9 # v5.0.0',
  'actions/deploy-pages@368f82528645a54fb793d4d04e342629a3f51346 # v5.0.1',
  'actions/setup-node@8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce # v7.2.0'
].freeze
EVENTS = %w[pull_request_target pull_request push workflow_run schedule workflow_dispatch].freeze
TOP_KEYS = %w[name run-name on permissions concurrency env jobs].freeze
JOB_KEYS = %w[name needs if runs-on environment timeout-minutes permissions outputs concurrency
              strategy env continue-on-error steps].freeze
STEP_KEYS = %w[id name if uses with run env shell working-directory timeout-minutes
               continue-on-error].freeze
# The workflow files there may be, each with its `name` and its whole `on:` value, exactly as parsed.
NO_RESULTS = ['challenges/*/submissions/**', 'challenges/*/results.jsonl'].freeze
FILES = {
  'submission.yml' => ['Submission', {
    'pull_request_target' => { 'types' => %w[opened synchronize reopened], 'branches' => %w[main] }
  }],
  'comment.yml' => ['Comment', {
    'workflow_run' => { 'workflows' => %w[Submission], 'types' => %w[completed] }
  }],
  'accept.yml' => ['Accept', {
    'push' => { 'branches' => %w[main], 'paths' => ['challenges/*/submissions/*.patch'] },
    'schedule' => [{ 'cron' => '23 5 * * *' }],
    'workflow_dispatch' => { 'inputs' => {
      'baseline' => {
        'description' => "record this challenge's baseline (slug); leave empty to drain",
        'required' => false, 'default' => ''
      },
      'slug' => {
        'description' => "drain this challenge (slug); leave both empty to start every challenge's drain",
        'required' => false, 'default' => ''
      }
    } }
  }],
  'site.yml' => ['Site', {
    'push' => { 'branches' => %w[main], 'paths-ignore' => NO_RESULTS },
    'workflow_run' => { 'workflows' => %w[Comment], 'types' => %w[completed] },
    'schedule' => [{ 'cron' => '41 5 * * *' }],
    'workflow_dispatch' => nil
  }],
  'preflight.yml' => ['Preflight', {
    'workflow_dispatch' => { 'inputs' => { 'slug' => { 'description' => 'challenges/<slug>', 'required' => true } } }
  }],
  'ci.yml' => ['CI', {
    'pull_request' => { 'paths-ignore' => NO_RESULTS },
    'push' => { 'branches' => %w[main], 'paths-ignore' => NO_RESULTS }
  }]
}.freeze
# The `with:` keys each pinned action may take (`repository` on checkout is W10's to refuse).
INPUTS = {
  'actions/checkout' => %w[ref fetch-depth persist-credentials ssh-key repository],
  'actions/upload-artifact' => %w[name path if-no-files-found],
  'actions/download-artifact' => %w[name pattern path run-id github-token],
  'actions/upload-pages-artifact' => %w[path],
  'actions/deploy-pages' => [],
  'actions/setup-node' => %w[node-version package-manager-cache]
}.freeze
RUNNER_TEMP = '${{ runner.temp }}/'.freeze
# A literal relative path: segments of [A-Za-z0-9._-], none of them `.` or `..`, an optional final `/`.
LITERAL_PATH = %r{\A(?!.*(?:\A|/)\.{1,2}(?:/|\z))[A-Za-z0-9._-]+(?:/[A-Za-z0-9._-]+)*/?\z}.freeze
# In a workflow_run workflow with a deploy-key job: the jobs that carry the guard, and its exact text.
GUARDS = {
  'comment.yml' => {
    'resolve' => "github.event.workflow_run.event == 'pull_request_target' && " \
                 "github.event.workflow_run.conclusion != 'cancelled'"
  }
}.freeze
STATUS_FUNCTION = /\b(success|always|cancelled|failure)\s*\(/i.freeze
# Where `${{ }}` may appear: these keys, and everything beneath them.
EXPR_TOP = %w[concurrency env].freeze
EXPR_JOB = %w[if runs-on environment concurrency outputs env].freeze
EXPR_STEP = %w[if with env].freeze
PRIVILEGED = [%w[comment.yml comment], %w[accept.yml record]].freeze
DEPLOY_KEY = '${{ secrets.RESULTS_DEPLOY_KEY }}'.freeze
SCOPES = %w[actions attestations checks contents deployments discussions id-token issues models
            packages pages pull-requests repository-projects security-events statuses].freeze
# The only job-level write permissions, by [file, job].
WRITES = {
  %w[comment.yml comment] => %w[pull-requests],
  %w[accept.yml next] => %w[actions],
  %w[site.yml deploy] => %w[pages id-token]
}.freeze
# A job whose WRITES hold only while its steps are exactly this one action.
WRITES_ONLY_STEP = { %w[site.yml deploy] => 'actions/deploy-pages@' }.freeze
UNTRUSTED_TEXT = ['pull_request.title', 'pull_request.body', 'head_commit.message', 'head.ref',
                  'head.label', 'head_ref', 'head_branch', 'workflow_run.display_title'].freeze
# The only places W9's text may appear: [file, job, step env key, exact value].
TEXT_ALLOWED = [
  ['comment.yml', 'resolve', 'HEAD_BRANCH', '${{ github.event.workflow_run.head_branch }}']
].freeze
HEAD_VALUE = /pull_request\.head\b|github\.head_ref\b|workflow_run\.head_|pull_requests\.(\d+|\*)\.head\b/.freeze

Fail = Struct.new(:rule, :file, :job, :step, :msg) do
  def to_s
    where = file.dup
    where << " job #{job}" if job
    where << " step #{step}" if step
    "#{rule} #{where}: #{msg}"
  end
end
Wf = Struct.new(:file, :text, :ast, :data)

# --- loading (W0 for anything that is not a plain, single YAML mapping) -------------------------

class TooDeep < StandardError; end

# Counts nesting from the parser's events, before any tree is built.
class DepthGuard < Psych::Handler
  def initialize
    super
    @depth = 0
  end

  def start_mapping(*)
    deeper
  end

  def start_sequence(*)
    deeper
  end

  def end_mapping
    @depth -= 1
  end

  def end_sequence
    @depth -= 1
  end

  def deeper
    @depth += 1
    raise TooDeep, "nested more than #{MAX_DEPTH} deep" if @depth > MAX_DEPTH
  end
end

def load(path)
  file = File.basename(path)
  text = File.binread(path).force_encoding(Encoding::UTF_8)
  return [nil, [Fail.new('W0', file, nil, nil, 'not valid UTF-8')]] unless text.valid_encoding?
  return [nil, [Fail.new('W0', file, nil, nil, 'empty file')]] if text.strip.empty?

  Psych::Parser.new(DepthGuard.new).parse(text)

  docs = Psych.parse_stream(text).children
  unless docs.size == 1
    return [nil, [Fail.new('W0', file, nil, nil, "#{docs.size} YAML documents, expected 1")]]
  end

  ast = docs[0].root
  bad = ast_problems(ast).map { |m| Fail.new('W0', file, nil, nil, m) }
  return [nil, bad] unless bad.empty?

  data = Psych.safe_load(text, aliases: false)
  return [nil, [Fail.new('W0', file, nil, nil, 'top level is not a mapping')]] unless data.is_a?(Hash)
  if data.key?(true) # Psych reads the key `on` as the boolean true
    if data.key?('on')
      return [nil, [Fail.new('W0', file, nil, nil, 'both `on` and `true` keys')]]
    end
    data = data.map { |k, v| [k == true ? 'on' : k, v] }.to_h
  end
  [Wf.new(file, text, ast, data), []]
rescue Psych::Exception, ArgumentError, TooDeep => e
  [nil, [Fail.new('W0', file, nil, nil, "does not parse: #{e.message.lines.first.to_s.strip}")]]
end

# YAML features the runner reads differently from Psych, or that hide a value: refuse them all.
def ast_problems(node, top = true)
  line = "line #{node.start_line + 1}"
  return ["#{line}: alias"] if node.is_a?(Psych::Nodes::Alias)

  out = []
  out << "#{line}: anchor &#{node.anchor}" if node.respond_to?(:anchor) && node.anchor
  out << "#{line}: tag #{node.tag}" if node.respond_to?(:tag) && node.tag
  case node
  when Psych::Nodes::Mapping
    seen = {}
    node.children.each_slice(2) do |k, v|
      unless k.is_a?(Psych::Nodes::Scalar)
        out << "#{line}: non-scalar key"
        next
      end
      out << "line #{k.start_line + 1}: duplicate key #{k.value}" if seen[k.value]
      out << "line #{k.start_line + 1}: merge key" if k.value == '<<'
      seen[k.value] = true
      out.concat(ast_problems(k, top && k.value == 'on'))
      out.concat(ast_problems(v, false))
    end
  when Psych::Nodes::Sequence
    node.children.each { |c| out.concat(ast_problems(c, false)) }
  when Psych::Nodes::Scalar
    if node.plain && node.value =~ /\A(yes|no|on|off)\z/i && !(top && node.value == 'on')
      out << "#{line}: unquoted #{node.value} (YAML 1.1 boolean; quote it)"
    end
  end
  out
end

# --- walking ------------------------------------------------------------------------------------

def jobs(wf)
  j = wf.data['jobs']
  j.is_a?(Hash) ? j.select { |_, v| v.is_a?(Hash) } : {}
end

def steps(job)
  s = job['steps']
  s.is_a?(Array) ? s.each_with_index.select { |st, _| st.is_a?(Hash) } : []
end

def step_label(step, i)
  label = (i + 1).to_s
  tag = step['id'] || step['name']
  tag ? "#{label} (#{tag})" : label
end

# Every string (keys and values) beneath `node`, with its key path.
def each_string(node, path = [], &blk)
  case node
  when Hash
    node.each do |k, v|
      blk.call(k.to_s, path) if k.is_a?(String)
      each_string(v, path + [k], &blk)
    end
  when Array then node.each_with_index { |v, i| each_string(v, path + [i], &blk) }
  when String then blk.call(node, path)
  end
end

def checkout?(step)
  step['uses'].is_a?(String) && step['uses'].downcase.start_with?('actions/checkout@')
end

def triggers(wf)
  on = wf.data['on']
  case on
  when String then [on]
  when Array then on
  when Hash then on.keys
  else []
  end
end

def ast_get(node, key)
  return nil unless node.is_a?(Psych::Nodes::Mapping)

  node.children.each_slice(2) { |k, v| return v if k.respond_to?(:value) && k.value == key.to_s }
  nil
end

# A string as the runner's expressions read it: lower case, ['x'], ["x"], [0] and [*] written as .x
def normal(s)
  s.downcase.gsub(/\[\s*['"]([^'"\]]*)['"]\s*\]/, '.\1').gsub(/\[\s*(\d+|\*)\s*\]/, '.\1')
end

def action(step)
  step['uses'].is_a?(String) ? step['uses'].split('@').first.downcase : nil
end

# [job, step] that a key path points into (nil where it does not).
def where(path)
  return [nil, nil] unless path[0] == 'jobs'

  [path[1], path[2] == 'steps' && path[3].is_a?(Integer) ? (path[3] + 1).to_s : nil]
end

def in_env?(path)
  path[0] == 'env' || (path[0] == 'jobs' && path[2] == 'env') ||
    (path[0] == 'jobs' && path[2] == 'steps' && path[4] == 'env')
end

# --- the rules ----------------------------------------------------------------------------------

def w0_structure(wf)
  f = []
  add = ->(job, step, msg) { f << Fail.new('W0', wf.file, job, step, msg) }
  (wf.data.keys - TOP_KEYS).each { |k| add.call(nil, nil, "unknown top-level key #{k}") }
  add.call(nil, nil, 'no `on`') unless wf.data.key?('on')
  j = wf.data['jobs']
  unless j.is_a?(Hash) && !j.empty?
    add.call(nil, nil, 'no jobs')
    return f
  end
  if wf.data.key?('env') && !scalar_map?(wf.data['env'])
    add.call(nil, nil, '`env` is not a mapping of scalars')
  end
  j.each do |id, job|
    unless job.is_a?(Hash)
      add.call(id, nil, 'job is not a mapping')
      next
    end
    (job.keys - JOB_KEYS).each { |k| add.call(id, nil, "unknown job key #{k}") }
    add.call(id, nil, '`env` is not a mapping of scalars') if job.key?('env') && !scalar_map?(job['env'])
    s = job['steps']
    unless s.is_a?(Array) && !s.empty?
      add.call(id, nil, 'no steps')
      next
    end
    s.each_with_index do |step, i|
      unless step.is_a?(Hash)
        add.call(id, (i + 1).to_s, 'step is not a mapping')
        next
      end
      sl = step_label(step, i)
      (step.keys - STEP_KEYS).each { |k| add.call(id, sl, "unknown step key #{k}") }
      unless step.key?('uses') ^ step.key?('run')
        add.call(id, sl, 'a step has exactly one of `uses` and `run`')
      end
      add.call(id, sl, '`run` is not a string') if step.key?('run') && !step['run'].is_a?(String)
      add.call(id, sl, '`uses` is not a string') if step.key?('uses') && !step['uses'].is_a?(String)
      %w[with env].each do |k|
        add.call(id, sl, "`#{k}` is not a mapping of scalars") if step.key?(k) && !scalar_map?(step[k])
      end
    end
  end
  f
end

def scalar_map?(h)
  h.is_a?(Hash) && h.all? { |k, v| k.is_a?(String) && [String, Integer, Float, TrueClass, FalseClass, NilClass].include?(v.class) }
end

def w1_pinned_actions(wf)
  f = []
  lines = wf.text.lines
  jobs_node = ast_get(wf.ast, 'jobs')
  jobs(wf).each do |id, job|
    steps_node = ast_get(ast_get(jobs_node, id), 'steps')
    steps(job).each do |step, i|
      next unless step.key?('uses')

      node = steps_node.respond_to?(:children) ? ast_get(steps_node.children[i], 'uses') : nil
      raw = node ? lines[node.start_line].to_s : ''
      m = raw.match(/\A\s*(?:-\s+)?uses:\s+(\S+)\s+#\s+(\S+)\s*\z/)
      ok = m && node.plain && node.value == m[1] && PINNED.include?("#{m[1]} # #{m[2]}")
      next if ok

      f << Fail.new('W1', wf.file, id, step_label(step, i),
                    "uses #{step['uses'].inspect} is not one of the pinned lines (`owner/repo@sha # vX.Y.Z`)")
    end
  end
  f
end

def w2_no_expressions_in_scripts(wf)
  found = {}
  each_string(wf.data) do |s, path|
    next unless s.include?('${{')

    msg = if path.include?('run') then '`run` contains ${{' # a `run` at any depth
          elsif !expression_allowed?(path) then "expression in `#{path.grep(String).last}`"
          end
    job, step = where(path)
    found[[job, step, msg]] ||= Fail.new('W2', wf.file, job, step, msg) if msg
  end
  found.values
end

def expression_allowed?(path)
  return EXPR_TOP.include?(path[0]) unless path[0] == 'jobs'
  return EXPR_JOB.include?(path[2]) unless path[2] == 'steps'

  EXPR_STEP.include?(path[4])
end

def w3_top_level_permissions(wf)
  return [] if wf.data.key?('permissions')

  [Fail.new('W3', wf.file, nil, nil, 'no top-level `permissions`')]
end

# The one job on another runner image, by [file, job], and its exact `runs-on`.
OTHER_RUNNERS = { %w[ci.yml arm] => 'ubuntu-24.04-arm' }.freeze

def w4_runner(wf)
  jobs(wf).map do |id, job|
    want = OTHER_RUNNERS.fetch([wf.file, id], 'ubuntu-24.04')
    next if job['runs-on'] == want

    Fail.new('W4', wf.file, id, nil, "runs-on #{job['runs-on'].inspect}, expected #{want}")
  end.compact
end

def w5_checkout_credentials(wf)
  f = []
  jobs(wf).each do |id, job|
    n = steps(job).count { |st, _| checkout?(st) }
    if PRIVILEGED.include?([wf.file, id]) && n != 1
      f << Fail.new('W5', wf.file, id, nil, "#{n} checkout steps in a deploy-key job: exactly one")
    end
    steps(job).each do |step, i|
      next unless checkout?(step)

      with = step['with'].is_a?(Hash) ? step['with'] : {}
      if with.key?('ssh-key')
        unless PRIVILEGED.include?([wf.file, id])
          f << Fail.new('W5', wf.file, id, step_label(step, i), '`ssh-key` outside comment.yml/comment and accept.yml/record')
        end
        next if with['ref'] == 'main'

        f << Fail.new('W5', wf.file, id, step_label(step, i), "`ssh-key` checkout of ref #{with['ref'].inspect}: only `ref: main`")
      elsif ![false, 'false'].include?(with['persist-credentials'])
        f << Fail.new('W5', wf.file, id, step_label(step, i), 'checkout without `persist-credentials: false`')
      end
    end
  end
  f
end

def w6_triggers(wf)
  f = []
  add = ->(msg) { f << Fail.new('W6', wf.file, nil, nil, msg) }
  keys = wf.ast.children.each_slice(2).map { |k, _| k.value }
  add.call('the trigger key is not literally `on`') unless keys.include?('on')
  t = triggers(wf)
  add.call('no triggers') if t.empty?
  t.reject { |e| EVENTS.include?(e) }.each { |e| add.call("trigger #{e.inspect} is not one of the policy events") }
  name, on = FILES[wf.file]
  if on.nil?
    add.call("not one of the workflow files #{FILES.keys.join(', ')}")
  else
    add.call("name #{wf.data['name'].inspect}, expected #{name.inspect}") unless wf.data['name'] == name
    add.call("`on:` is #{wf.data['on'].inspect}, expected exactly #{on.inspect}") unless wf.data['on'] == on
  end
  f
end

def w7_environment_and_secrets(wf)
  f = []
  jobs(wf).each do |id, job|
    next unless job.key?('environment')

    env = job['environment']
    name = env.is_a?(Hash) ? env['name'] : env
    allowed = if !name.is_a?(String) || name.include?('${{') then false
              elsif name.casecmp('results').zero? then PRIVILEGED.include?([wf.file, id])
              elsif name.casecmp('github-pages').zero? then [wf.file, id] == %w[site.yml deploy]
              else false
              end
    f << Fail.new('W7', wf.file, id, nil, "environment #{name.inspect} not allowed in this job") unless allowed
  end
  each_string(wf.data) do |s, path|
    next unless s.scan(/\$\{\{(.*?)\}\}/m).flatten.any? { |e| e =~ /\bsecrets\b/i }

    job, n = where(path)
    all = jobs(wf).fetch(job, {})['steps']
    step = n && all.is_a?(Array) ? all[n.to_i - 1] : nil
    ok = PRIVILEGED.include?([wf.file, job]) && step.is_a?(Hash) && checkout?(step) &&
         path[4..-1] == %w[with ssh-key] && s == DEPLOY_KEY
    next if ok

    f << Fail.new('W7', wf.file, job, n, "`secrets` outside the deploy key's checkout: #{s.strip}")
  end
  f
end

def w8_untrusted_side(wf)
  return [] unless wf.file == 'submission.yml' || triggers(wf).include?('pull_request_target')

  f = []
  add = ->(job, msg) { f << Fail.new('W8', wf.file, job, nil, msg) }
  add.call(nil, 'contains `secrets`') if wf.text =~ /\bsecrets\s*[.\[]/i || wf.text =~ /\$\{\{[^}]*\bsecrets\b/i
  walk_keys(wf.data) { |k, path| add.call(where(path)[0], '`environment` on the untrusted side') if k == 'environment' }
  perm_ok = lambda do |perms, job|
    allowed = { 'contents' => 'read' }
    allowed['actions'] = 'read' if job == 'gate'
    perms.is_a?(Hash) && perms.all? { |k, v| allowed[k] == v }
  end
  add.call(nil, "top-level permissions #{wf.data['permissions'].inspect}: only contents: read") unless perm_ok.call(wf.data['permissions'], nil)
  jobs(wf).each do |id, job|
    next unless job.key?('permissions')
    next if perm_ok.call(job['permissions'], id)

    add.call(id, "permissions #{job['permissions'].inspect}: only contents: read (and actions: read in gate)")
  end
  f
end

def walk_keys(node, path = [], &blk)
  case node
  when Hash then node.each { |k, v| blk.call(k, path); walk_keys(v, path + [k], &blk) }
  when Array then node.each_with_index { |v, i| walk_keys(v, path + [i], &blk) }
  end
end

def w9_untrusted_text(wf)
  f = []
  blank_allowed(wf).lines.each_with_index do |line, i|
    n = normal(line)
    UNTRUSTED_TEXT.each do |needle|
      f << Fail.new('W9', wf.file, nil, nil, "line #{i + 1} contains #{needle}") if n.include?(needle)
    end
  end
  f
end

# The file's text with each TEXT_ALLOWED pair (its key and exact value, at its place) blanked out: only
# those two nodes are exempt, not their line, a flow-mapping neighbour or a comment after them.
def blank_allowed(wf)
  lines = wf.text.lines.map(&:dup)
  TEXT_ALLOWED.select { |file, _, _, _| file == wf.file }.each do |_, job, key, value|
    steps_node = ast_get(ast_get(ast_get(wf.ast, 'jobs'), job), 'steps')
    next unless steps_node.is_a?(Psych::Nodes::Sequence)

    steps_node.children.each do |st|
      env = ast_get(st, 'env')
      next unless env.is_a?(Psych::Nodes::Mapping)

      env.children.each_slice(2) do |k, v|
        next unless k.is_a?(Psych::Nodes::Scalar) && k.value == key && v.is_a?(Psych::Nodes::Scalar) && v.value == value

        [k, v].each do |n| # the key's name is untrusted text too (HEAD_BRANCH)
          next unless n.start_line == n.end_line

          lines[n.start_line][n.start_column...n.end_column] = ' ' * (n.end_column - n.start_column)
        end
      end
    end
  end
  lines.join
end

# submission.yml's gate job hands its `base` output straight from step `gate`, which runs gate.sh.
def gate_base_pinned?(wf)
  gate = jobs(wf)['gate']
  return false unless gate && gate['outputs'].is_a?(Hash) &&
                      gate['outputs']['base'] == '${{ steps.gate.outputs.base }}'

  named = steps(gate).map(&:first).select { |st| st['id'].to_s.casecmp('gate').zero? }
  named.size == 1 && named[0]['run'] == 'scripts/ci/gate.sh'
end

def w10_checkout_ref(wf)
  f = []
  pr_side = (triggers(wf) & %w[pull_request_target workflow_run]).any?
  jobs(wf).each do |id, job|
    steps(job).each do |step, i|
      next unless checkout?(step) && step['with'].is_a?(Hash)

      with = step['with']
      if with.key?('repository')
        f << Fail.new('W10', wf.file, id, step_label(step, i), "checkout of repository #{with['repository'].inspect}")
      end
      next unless with.key?('ref')

      ref = with['ref']
      if normal(ref.to_s) =~ /merge_commit_sha|refs\/pull\//
        f << Fail.new('W10', wf.file, id, step_label(step, i), "checkout of ref #{ref.inspect}")
        next
      end
      next unless pr_side
      next if ['main', 'refs/heads/main'].include?(ref)
      next if [wf.file, id] == %w[submission.yml score] && ref == '${{ needs.gate.outputs.base }}' &&
              gate_base_pinned?(wf)

      f << Fail.new('W10', wf.file, id, step_label(step, i), "checkout of ref #{ref.inspect} in a #{(triggers(wf) & %w[pull_request_target workflow_run]).join('/')} workflow")
    end
  end
  f
end

def w11_permissions(wf)
  f = []
  check = lambda do |perms, job|
    unless perms.is_a?(Hash)
      f << Fail.new('W11', wf.file, job, nil, "permissions #{perms.inspect}: must be a mapping (never write-all)")
      return
    end
    perms.each do |scope, level|
      unless SCOPES.include?(scope) && %w[read write none].include?(level)
        f << Fail.new('W11', wf.file, job, nil, "unknown permission #{scope.inspect}: #{level.inspect}")
        next
      end
      next unless level == 'write'
      next if job && WRITES.fetch([wf.file, job], []).include?(scope) && only_step_ok?(wf, job)

      f << Fail.new('W11', wf.file, job, nil, "#{scope}: write not allowed #{job ? 'in this job' : 'at the top level'}")
    end
  end
  check.call(wf.data['permissions'], nil) if wf.data.key?('permissions')
  jobs(wf).each { |id, job| check.call(job['permissions'], id) if job.key?('permissions') }
  f
end

def only_step_ok?(wf, job)
  want = WRITES_ONLY_STEP[[wf.file, job]]
  return true unless want

  s = jobs(wf)[job]['steps']
  s.is_a?(Array) && s.size == 1 && s[0].is_a?(Hash) && s[0]['uses'].to_s.start_with?(want)
end

def w12_continue_on_error(wf)
  f = []
  jobs(wf).each do |id, job|
    if job.key?('continue-on-error') && job['continue-on-error'] != false
      f << Fail.new('W12', wf.file, id, nil, '`continue-on-error` on a job')
    end
    steps(job).each do |step, i|
      next unless step.key?('continue-on-error') && step['continue-on-error'] != false

      download = step['uses'].is_a?(String) && step['uses'].start_with?('actions/download-artifact@')
      next if download && step['continue-on-error'] == true

      f << Fail.new('W12', wf.file, id, step_label(step, i), "`continue-on-error: #{step['continue-on-error']}` on a step that is not a download")
    end
  end
  f
end

def w13_head_values_in_env(wf)
  f = []
  each_string(wf.data) do |s, path|
    next unless normal(s) =~ HEAD_VALUE
    next if in_env?(path)

    job, step = where(path)
    f << Fail.new('W13', wf.file, job, step, "PR head value outside `env:` (in #{path.last(2).join('.')})")
  end
  f
end

def w14_action_inputs(wf)
  f = []
  jobs(wf).each do |id, job|
    steps(job).each do |step, i|
      allowed = INPUTS[action(step)]
      next unless allowed # an action not pinned is W1's

      with = step['with'].is_a?(Hash) ? step['with'] : {}
      add = ->(msg) { f << Fail.new('W14', wf.file, id, step_label(step, i), msg) }
      (with.keys - allowed).each { |k| add.call("#{action(step)} does not take `#{k}`") }
      case action(step)
      when 'actions/setup-node'
        add.call('setup-node `package-manager-cache` must be `false`') unless with['package-manager-cache'] == false
        unless with['node-version'].is_a?(String) && with['node-version'].match?(/\A\d+\.\d+\.\d+\z/)
          add.call('setup-node `node-version` must be a literal X.Y.Z')
        end
      when 'actions/download-artifact'
        if with.key?('github-token') && with['github-token'] != '${{ github.token }}'
          add.call('download-artifact `github-token` other than ${{ github.token }}')
        end
        path = with['path']
        if PRIVILEGED.include?([wf.file, id]) && !(path.is_a?(String) && path.start_with?(RUNNER_TEMP))
          add.call("download into #{path.inspect} in a deploy-key job: only under #{RUNNER_TEMP}")
        elsif with.key?('path') && !literal_path?(path)
          add.call("download path #{path.inspect}: a literal (#{RUNNER_TEMP} allowed first), no `..`")
        end
      when 'actions/upload-artifact'
        add.call('upload-artifact in a deploy-key job') if PRIVILEGED.include?([wf.file, id])
        with['path'].to_s.lines.map(&:strip).reject(&:empty?).each do |p|
          add.call("upload path #{p.inspect}: a literal (#{RUNNER_TEMP} allowed first), no `..`") unless literal_path?(p)
        end
        add.call('upload-artifact without `path`') if with['path'].to_s.strip.empty?
      end
    end
  end
  f
end

# `${{ runner.temp }}/` at most once, at the start, then a literal relative path.
def literal_path?(path)
  return false unless path.is_a?(String)

  rest = path.start_with?(RUNNER_TEMP) ? path[RUNNER_TEMP.size..-1] : path
  rest.match?(LITERAL_PATH)
end

# A workflow_run workflow holding a deploy-key job: the GUARDS jobs carry their exact `if`, and every
# other job needs a guarded job and uses no status-check function (so it is skipped with it).
def w15_workflow_run_guard(wf)
  all = jobs(wf)
  return [] unless triggers(wf).include?('workflow_run') && all.keys.any? { |id| PRIVILEGED.include?([wf.file, id]) }

  want = GUARDS.fetch(wf.file, {})
  f = want.reject { |id, cond| all[id] && all[id]['if'] == cond }.map do |id, cond|
    Fail.new('W15', wf.file, id, nil, "the guard job's `if` is not exactly `#{cond}`")
  end
  guarded = want.keys.select { |id| all[id] && all[id]['if'] == want[id] }
  loop do
    more = (all.keys - guarded).select do |id|
      (Array(all[id]['needs']) & guarded).any? && all[id]['if'].to_s !~ STATUS_FUNCTION
    end
    break if more.empty?

    guarded.concat(more)
  end
  f + (all.keys - guarded - want.keys).map do |id|
    Fail.new('W15', wf.file, id, nil, 'job does not inherit the guard (needs a guarded job, no status-check function)')
  end
end

RULES = %i[w0_structure w1_pinned_actions w2_no_expressions_in_scripts w3_top_level_permissions
           w4_runner w5_checkout_credentials w6_triggers w7_environment_and_secrets
           w8_untrusted_side w9_untrusted_text w10_checkout_ref w11_permissions
           w12_continue_on_error w13_head_values_in_env w14_action_inputs
           w15_workflow_run_guard].freeze

def check_file(path)
  file = File.basename(path)
  return [Fail.new('W0', file, nil, nil, 'a symlink')] if File.symlink?(path)
  return [Fail.new('W0', file, nil, nil, 'not a regular file')] unless File.file?(path)
  return [Fail.new('W0', file, nil, nil, "larger than #{MAX_BYTES} bytes")] if File.size(path) > MAX_BYTES

  wf, fails = load(path)
  return fails unless wf

  RULES.flat_map do |rule|
    send(rule, wf)
  rescue Exception => e # rubocop:disable Lint/RescueException -- a rule that cannot read the file fails it
    [Fail.new('W0', wf.file, nil, nil, "#{rule} could not run: #{e.class}: #{e.message.lines.first.to_s.strip}")]
  end
rescue Exception => e # rubocop:disable Lint/RescueException -- includes SystemStackError, NoMemoryError
  [Fail.new('W0', file, nil, nil, "could not be checked: #{e.class}: #{e.message.lines.first.to_s.strip}")]
end

dir = ARGV.fetch(0)
files = Dir.exist?(dir) ? Dir.children(dir).select { |n| n =~ /\.ya?ml\z/i }.sort.map { |n| File.join(dir, n) } : []
if files.empty?
  puts 'no workflows'
  exit 1
end
fails = files.flat_map { |p| check_file(p) }
fails.each { |x| puts x }
puts "#{files.size} workflow file(s), #{fails.size} failure(s)"
exit(fails.empty? ? 0 : 1)
RUBY
)

check() { ruby -ryaml -e "$CHECKER" "$1"; }

FAILS=0
fail() {
  printf 'FAIL %s\n' "$1"
  FAILS=$((FAILS + 1))
}

# compare_to_good DIR: every file in DIR is byte-identical to fixtures/workflows/good/<name>, so a
# workflow change is always a visible fixture change. Prints a W0 line per difference.
compare_to_good() {
  local f name bad=0
  for f in "$1"/*; do
    [ -e "$f" ] || [ -L "$f" ] || continue
    name=$(basename "$f")
    if [ ! -f "$FIXTURES/good/$name" ]; then
      echo "W0 $name: no copy in scripts/test/fixtures/workflows/good/"
      bad=1
    elif ! cmp -s "$f" "$FIXTURES/good/$name"; then
      echo "W0 $name: differs from scripts/test/fixtures/workflows/good/$name"
      bad=1
    else
      echo "ok $name is identical to its good/ copy"
    fi
  done
  return "$bad"
}

# Every fixture case must make exactly its expected rules fire (none, and exit 0, for the good one),
# and every rule must be shown to fire on its own in at least one case.
self_test() {
  local case_dir name want got out rc covered=' ' rule empty
  for case_dir in "$FIXTURES"/*/; do
    if [ ! -d "$case_dir" ]; then
      fail "no fixture cases in $FIXTURES"
      break
    fi
    name=$(basename "$case_dir")
    if [ ! -f "$case_dir/expect" ]; then
      fail "fixture $name: no expect file"
      continue
    fi
    want=$(tr ' ' '\n' <"$case_dir/expect" | sed '/^$/d' | sort -u | tr '\n' ' ')
    set +e
    out=$(check "$case_dir")
    rc=$?
    set -e
    got=$(printf '%s\n' "$out" | sed -n 's/^\(W[0-9][0-9]*\) .*/\1/p' | sort -u | tr '\n' ' ')
    if [ "$got" != "$want" ] || { [ -z "$want" ] && [ "$rc" != 0 ]; } || { [ -n "$want" ] && [ "$rc" != 1 ]; }; then
      fail "fixture $name: want [${want}] exit $([ -z "$want" ] && echo 0 || echo 1), got [${got}] exit $rc"
      printf '%s\n' "$out" | sed 's/^/    /'
    else
      printf 'ok fixture %s [%s]\n' "$name" "${want% }"
    fi
    case "$want" in *' '?*' ') ;; ?*) covered="$covered${want}" ;; esac
  done
  for rule in W0 W1 W2 W3 W4 W5 W6 W7 W8 W9 W10 W11 W12 W13 W14 W15; do
    case "$covered" in *" $rule "*) ;; *) fail "no fixture fires $rule alone" ;; esac
  done
  copies=$(mktemp -d "${TMPDIR:-/tmp}/workflows-test.XXXXXX")
  cp "$FIXTURES/good/submission.yml" "$copies/"
  if compare_to_good "$copies" >/dev/null; then
    echo 'ok good/ comparison passes an identical copy'
  else fail 'good/ comparison refused an identical copy'; fi
  printf '# changed\n' >>"$copies/submission.yml"
  if out=$(compare_to_good "$copies"); then
    fail 'good/ comparison passed a changed copy'
  else
    case "$out" in *'W0 submission.yml: differs'*) echo 'ok good/ comparison refuses a changed copy' ;; *) fail "good/ comparison: $out" ;; esac
  fi
  cp "$FIXTURES/good/submission.yml" "$copies/submission.yml"
  cp "$FIXTURES/good/submission.yml" "$copies/extra.yml"
  if out=$(compare_to_good "$copies"); then
    fail 'good/ comparison passed a file with no copy'
  else
    case "$out" in *'W0 extra.yml: no copy'*) echo 'ok good/ comparison refuses a file with no copy' ;; *) fail "good/ comparison: $out" ;; esac
  fi
  rm -f "$copies/submission.yml" "$copies/extra.yml"
  rmdir "$copies"
  empty=$(mktemp -d "${TMPDIR:-/tmp}/workflows-test.XXXXXX")
  set +e
  out=$(check "$empty")
  rc=$?
  set -e
  rmdir "$empty"
  if [ "$rc" = 1 ] && [ "$out" = 'no workflows' ]; then
    echo 'ok empty directory: no workflows'
  else fail "empty directory: exit $rc, $out"; fi
}

case "${1:-}" in
--dir)
  check "${2:?--dir needs a directory}"
  exit
  ;;
--self-test)
  self_test
  ;;
'')
  if check "$REPO/.github/workflows"; then
    echo 'ok .github/workflows'
  else fail '.github/workflows'; fi
  compare_to_good "$REPO/.github/workflows" || fail 'workflow files differ from their good/ copies'
  self_test
  ;;
*)
  echo 'usage: workflows.test.sh [--dir DIR | --self-test]' >&2
  exit 2
  ;;
esac

if [ "$FAILS" != 0 ]; then
  printf '%s failed\n' "$FAILS"
  exit 1
fi
echo 'all passed'
