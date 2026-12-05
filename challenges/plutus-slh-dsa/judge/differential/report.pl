#!/usr/bin/env perl
# report.pl: the human-readable lines of run-ci.sh's log (see run-ci.sh).
#
#   report.pl show <title> <file> <lines>
#       The file's size, then at most <lines> lines of its first 4 KiB.
#   report.pl divergence <row> <label> <expect>     (a report on stdin)
#       First line, for run-ci.sh only: "<verdict> <timed-out> <run-direct>
#       <observed>", verdict = unknown | as-expected | contradicted |
#       uncheckable, the next two 0 or 1, observed the outcome below. Then the
#       probe's line, the Haskell output, and a ::warning:: (unknown)
#       or ::error:: (contradicted, uncheckable, or rust-laxer whatever the
#       expectation: the judge returned a value where the node fails;
#       run-ci.sh exits 1 on it, "unknown" included).
#   report.pl agreement <name>                      (a report on stdin)
#       One line per case; the Haskell output of every case that did not agree.
#
# The report is what `uplc-judge differential --raw` printed. Every printed
# line is printable ASCII (anything else becomes "?", as text::published
# does) and at most 200 characters (320 for a divergence probe's line);
# Haskell output is cut to a few lines.
use strict;
use warnings;
use JSON::PP ();

my $LINE = 200;
my $LONG_LINE = 320;    # a divergence probe's line: two outcomes in one
my $RAW_LINES = 8;    # of a report's Haskell output, empty lines left out

# text::published: printable ASCII only, cut to $max characters ending "...".
sub published {
    my ($s, $max) = @_;
    $s = '' unless defined $s;
    $s =~ s/[^\x20-\x7e]/?/g;
    return length($s) > $max ? substr($s, 0, $max - 3) . '...' : $s;
}

# At most $n lines of $text, each published and prefixed "    | ";
# empty lines left out when $skip_empty.
sub raw_lines {
    my ($text, $n, $skip_empty) = @_;
    my @l = split /\n/, (defined $text ? $text : ''), -1;
    pop @l if @l && $l[-1] eq '';
    @l = grep { $_ ne '' } @l if $skip_empty;
    my $more = @l > $n ? @l - $n : 0;
    splice(@l, $n) if $more;
    print '    | ', published($_, $LINE - 6), "\n" for @l;
    print "    | ... ($more more lines not shown)\n" if $more;
}

# A workflow command's message: one line, no "%" (which would be decoded).
sub command_text {
    my ($s) = @_;
    $s = published($s, 180);
    $s =~ s/%/ percent/g;
    return $s;
}

my $mode = shift @ARGV;
$mode = '' unless defined $mode;

if ($mode eq 'show') {
    my ($title, $file, $n) = @ARGV;
    my $fh;
    unless (open $fh, '<:raw', $file) {
        print '    --- ', published($title, 60), ": unreadable ---\n";
        exit 0;
    }
    my $size = -s $file;
    my $buf = '';
    read $fh, $buf, 4096;
    close $fh;
    print '    --- ', published($title, 60), ": $size bytes",
      ($size > 4096 ? ', its first 4096 shown' : ''), " ---\n";
    raw_lines($buf, $n);
    exit 0;
}

my $text = do { local $/; <STDIN> };
$text = '' unless defined $text;
my $r = eval { JSON::PP->new->decode($text) };
my $case;
$case = $r->{cases}[0] if ref $r eq 'HASH' && ref $r->{cases} eq 'ARRAY';

# Why there is no case to read, or undef.
sub no_case {
    return 'the judge printed no JSON report: ' . published($text, 120) unless ref $r eq 'HASH';
    return 'judge error: ' . published($r->{error}, 100) if defined $r->{error};
    unless ($r->{ran}) {
        my $d = published($r->{detail}, 100);
        return $d =~ /^not run/ ? $d : "not run: $d";
    }
    return 'the report has no case' unless ref $case eq 'HASH';
    return undef;
}

sub evaluated {
    my ($h) = @_;
    return defined $h->{cpu} && defined $h->{mem};
}

# Haskell printed something run-ci.sh cannot read: its exit status is known,
# but a budget line or (on success) the result is missing.
sub unparsed {
    my ($h) = @_;
    return !evaluated($h) || ($h->{ok} && !defined $h->{result});
}

# What ours did: "error", "value", or undef when the report does not say.
sub ours_kind {
    my ($o) = @_;
    return undef unless ref $o eq 'HASH';
    return 'error' if defined $o->{code};
    for my $k (qw(int bool unit bytes cbor digest term)) {
        return 'value' if exists $o->{$k};
    }
    return undef;
}

sub ours_text {
    my ($o) = @_;
    return 'no result' unless ref $o eq 'HASH';
    return 'error ' . published($o->{code}, 40) if defined $o->{code};
    return 'value int ' . published($o->{int}, 60) if exists $o->{int};
    return 'value bool ' . ($o->{bool} ? 'true' : 'false') if exists $o->{bool};
    return 'value unit' if exists $o->{unit};
    return 'value bytes #' . published($o->{bytes}, 60) if exists $o->{bytes};
    return 'value data cbor ' . published($o->{cbor}, 60) if exists $o->{cbor};
    if (ref $o->{digest} eq 'HASH') {
        my $d = $o->{digest};
        return 'value digest ' . published($d->{kind}, 8) . ' len ' . published($d->{len}, 12)
          . ' sha256 ' . published(substr($d->{sha256} // '', 0, 16), 16) . '...';
    }
    return 'value ' . published($o->{term}, 60) if exists $o->{term};
    return 'unreadable';
}

sub haskell_text {
    my ($h) = @_;
    my $budget = evaluated($h) ? "cpu $h->{cpu}, mem $h->{mem}" : 'no budget lines';
    if ($h->{ok}) {
        my $t = defined $h->{result} ? 'value ' . published($h->{result}, 80) : 'succeeded';
        $t .= " ($budget)";
        $t .= ' UNPARSED' if unparsed($h);
        return $t;
    }
    return evaluated($h) ? "failed (evaluated: $budget)" : 'failed (not evaluated: no budget lines) UNPARSED';
}

if ($mode eq 'divergence') {
    my ($row, $label, $expect) = @ARGV;
    my ($rust, $haskell, $observed, $timed_out, $direct) = ('not evaluated', '', 'not-compared', 0, 0);
    my $h;
    my $why = no_case();
    if (defined $why) {
        $haskell = $why;
    } else {
        $rust = ours_text($case->{ours});
        $h = $case->{haskell};
        if (ref $h ne 'HASH') {
            my $infra = published($case->{why}, 100);
            $haskell = $infra;
            $timed_out = 1 if $infra =~ /timeout|timed out/;
            $direct = 1 if $infra =~ /exited with status|killed by signal/;
        } else {
            $haskell = haskell_text($h);
            my $ours = ours_kind($case->{ours});
            my $a = $case->{agree};
            # An outcome is recorded only from Haskell output that was read
            # (both budget lines, and the result on success).
            if (!defined $ours || unparsed($h)) {
                $observed = 'not-compared';
            } elsif ($ours eq 'error') {
                if (!$h->{ok}) {
                    $observed = 'agree';
                } elsif ($case->{ours}{budget_exceeded} && defined $a && $a) {
                    # Ours ran out of budget, Haskell succeeded above the cap:
                    # the judge's verdict is agreement (the node fails too).
                    $observed = 'agree';
                } else {
                    $observed = 'rust-stricter';
                }
            } elsif (!$h->{ok}) {
                $observed = 'rust-laxer';
            } else {
                $observed = !defined $a ? 'not-compared' : $a ? 'agree' : 'mismatch';
            }
        }
    }
    my $verdict = $expect eq 'unknown' ? 'unknown'
      : $observed eq $expect ? 'as-expected'
      : $observed eq 'not-compared' ? 'uncheckable'
      : 'contradicted';
    print "$verdict $timed_out $direct $observed\n";
    my $line = "divergence row $row $label: rust $rust | haskell $haskell | observed $observed | expect $expect";
    $line .= ' | ' . published($case->{why}, 120)
      if $observed eq 'mismatch' && ref $case eq 'HASH' && defined $case->{why};
    print published($line, $LONG_LINE), "\n";
    raw_lines($h->{raw}, $RAW_LINES, 1) if ref $h eq 'HASH' && defined $h->{raw};
    my $title = "Divergence row $row";
    if ($observed eq 'rust-laxer') {
        print "::error title=${title}: rust-laxer::", command_text("$label: the judge returned a value where the node fails (add a guard to GUARDS in kit/src/eval.rs); expect $expect"), "\n";
    }
    if ($verdict eq 'unknown' && $observed ne 'rust-laxer') {
        print "::warning title=${title}::", command_text("$label: observed $observed (rust $rust; haskell $haskell); expect unknown"), "\n";
    } elsif ($verdict ne 'as-expected') {
        print "::error title=${title}::", command_text("$label: observed $observed, expected $expect"), "\n";
    }
    if (my $summary = $ENV{GITHUB_STEP_SUMMARY}) {
        if (open my $fh, '>>', $summary) {
            my $cell = sub { my $s = published($_[0], 80); $s =~ s/\|/\\|/g; $s };
            print $fh '| ', join(' | ', $row, $label, $cell->($rust), $cell->($haskell), $observed, $expect), " |\n";
            close $fh;
        }
    }
    exit 0;
}

if ($mode eq 'agreement') {
    my ($name) = @ARGV;
    my $why = no_case();
    if (defined $why) {
        print "  $why\n";
        exit 0;
    }
    for my $c (@{$r->{cases}}) {
        next unless ref $c eq 'HASH';
        my $id = published($c->{id}, 64);
        my $h = $c->{haskell};
        my $tag = ref $h eq 'HASH' && unparsed($h) ? ' [UNPARSED]' : '';
        my $a = $c->{agree};
        if (defined $a && $a) {
            print "  case $id: agree$tag\n";
            next;
        }
        my $what = defined $a ? 'DISAGREE' : 'not compared';
        print '  ', published("case $id: $what$tag: " . ($c->{why} // ''), $LINE), "\n";
        print '    ours: ', ours_text($c->{ours}), '; haskell: ',
          (ref $h eq 'HASH' ? haskell_text($h) : 'none'), "\n";
        raw_lines($h->{raw}, $RAW_LINES, 1) if ref $h eq 'HASH' && defined $h->{raw};
    }
    if (!$r->{ok}) {
        print '::error title=Differential ', command_text($name), '::',
          command_text(defined $r->{detail} ? $r->{detail} : 'not ok'), "\n";
    }
    exit 0;
}

print STDERR "usage: report.pl show <title> <file> <lines> | divergence <row> <label> <expect> | agreement <name>\n";
exit 2;
