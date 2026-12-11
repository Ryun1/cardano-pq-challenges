"""The official ML-DSA-44 vectors (see SOURCE.md): trims the pinned Wycheproof file, and extracts official.json.

usage:
  python3 -I extract.py
      Reads the trimmed file next to this file (wycheproof-mldsa-44-verify.json), checks its pinned sha256 and
      rewrites official.json, which must come out byte-identical. Offline.
  python3 -I extract.py trim UPSTREAM
      UPSTREAM  C2SP/wycheproof testvectors_v1/mldsa_44_verify_test.json at the pinned commit
      Checks the upstream sha256, writes the trimmed file deterministically (the 15 chosen cases, their two test
      groups with their public keys and sources, and the notes of the flags they carry), checks its pinned sha256,
      then re-extracts.
Any failed check exits 1 with a message. Standard library only."""
import hashlib, json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "official.json")
TRIMMED = os.path.join(HERE, "wycheproof-mldsa-44-verify.json")
COMMIT = "c0cfeee0654850a5f407628a00381e6e685227cd"
UPSTREAM_PATH = "testvectors_v1/mldsa_44_verify_test.json"
UPSTREAM_PIN = "f70759c95146ff3057ae9708438f6e8d25ba822e3af11d2e87bb20d9a9c39d0e"
TRIM_PIN = "5a6d941f84eb55948dd0a6530227804da84cb67c1349c1f6fcb58a4988c4dabc"
PK_LEN, MSG_LEN, SIG_LEN = 1312, 32, 2420
# The chosen cases, in this order: the five invalid hint encodings, then the ten valid boundary conditions.
INVALID = [15, 16, 17, 18, 19]
VALID = [56, 57, 58, 59, 60, 61, 62, 63, 79, 80]
CHOSEN = INVALID + VALID


def fail(msg):
    sys.stderr.write("extract.py: %s\n" % msg)
    sys.exit(1)


def check(cond, msg):
    if not cond:
        fail(msg)


def load(path, pin, what):
    with open(path, "rb") as f:
        raw = f.read()
    got = hashlib.sha256(raw).hexdigest()
    check(got == pin, "%s has sha256 %s, not the pinned %s" % (what, got, pin))
    return json.loads(raw)


def dump(path, doc):
    with open(path, "w", encoding="ascii", newline="\n") as f:
        json.dump(doc, f, indent=1)
        f.write("\n")


def chosen(doc):
    """(group, test) for each chosen tcId, in CHOSEN's order, each checked: ML-DSA-44, MlDsaVerify, a
    1,312-byte key, a 32-byte message, a 2,420-byte signature, no context, the expected result and flag."""
    check(doc.get("algorithm") == "ML-DSA-44", "not the ML-DSA-44 file")
    found = {}
    for g in doc["testGroups"]:
        for t in g["tests"]:
            if t["tcId"] in CHOSEN:
                check(t["tcId"] not in found, "tcId %d twice" % t["tcId"])
                found[t["tcId"]] = (g, t)
    out = []
    for tc in CHOSEN:
        check(tc in found, "no tcId %d" % tc)
        g, t = found[tc]
        check(g["type"] == "MlDsaVerify", "tcId %d: group type %r" % (tc, g["type"]))
        check(len(g["publicKey"]) == 2 * PK_LEN, "tcId %d: key length" % tc)
        check(len(t["msg"]) == 2 * MSG_LEN and len(t["sig"]) == 2 * SIG_LEN, "tcId %d: message or signature length" % tc)
        check("ctx" not in t, "tcId %d has a context" % tc)
        want = "invalid" if tc in INVALID else "valid"
        check(t["result"] == want, "tcId %d: result %r, expected %r" % (tc, t["result"], want))
        flag = "InvalidHintsEncoding" if tc in INVALID else "BoundaryCondition"
        check(flag in t["flags"], "tcId %d: flags %r" % (tc, t["flags"]))
        out.append((g, t))
    return out


def trim(upstream_path):
    doc = load(upstream_path, UPSTREAM_PIN, "upstream Wycheproof file " + upstream_path)
    keep = chosen(doc)
    groups = []
    for g, t in keep:
        if not groups or groups[-1]["publicKey"] != g["publicKey"]:
            groups.append({**{k: v for k, v in g.items() if k != "tests"}, "tests": []})
        groups[-1]["tests"].append(t)
    flags = sorted({f for _, t in keep for f in t["flags"]})
    dump(TRIMMED, {
        "algorithm": doc["algorithm"],
        "header": doc["header"],
        "notes": {f: doc["notes"][f] for f in flags},
        "numberOfTests": len(keep),
        "schema": doc["schema"],
        "testGroups": groups,
    })
    with open(TRIMMED, "rb") as f:
        got = hashlib.sha256(f.read()).hexdigest()
    check(got == TRIM_PIN, "the trimmed file came out with sha256 %s, not the pinned %s" % (got, TRIM_PIN))
    print("extract.py: wrote %s (%d cases)" % (TRIMMED, len(keep)))


def extract():
    doc = load(TRIMMED, TRIM_PIN, TRIMMED)
    src = "C2SP/wycheproof@%s %s" % (COMMIT, UPSTREAM_PATH)
    vectors = []
    for g, t in chosen(doc):
        vectors.append({
            "name": "wycheproof.%d" % t["tcId"],
            "source": "%s tcId %d" % (src, t["tcId"]),
            "comment": t["comment"],
            "flags": t["flags"],
            "pk": g["publicKey"].lower(),
            "msg": t["msg"].lower(),
            "sig": t["sig"].lower(),
            "valid": t["result"] == "valid",
        })
    dump(OUT, {"vectors": vectors})
    print("extract.py: wrote %d vectors to %s" % (len(vectors), OUT))


def main(argv):
    if len(argv) == 1:
        extract()
    elif len(argv) == 3 and argv[1] == "trim":
        trim(argv[2])
        extract()
    else:
        sys.stderr.write(__doc__ + "\n")
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
