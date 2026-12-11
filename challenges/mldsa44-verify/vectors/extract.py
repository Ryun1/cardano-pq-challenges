"""The official ML-DSA-44 vectors (see SOURCE.md): trims the pinned upstream files, and extracts official.json.

usage:
  python3 -I extract.py
      Reads the two trimmed files next to this file (acvp-sigver-ml-dsa-44.json, cip0206-ml-dsa-44.json),
      checks their pinned sha256 and rewrites official.json, which must come out byte-identical. Offline.
  python3 -I extract.py trim ACVP CIP
      ACVP  ACVP-Server gen-val/json-files/ML-DSA-sigVer-FIPS204/internalProjection.json at the pinned commit
      CIP   CIP-0206/test-vectors.json at cardano-foundation/CIPs PR #1300's head
      Checks the upstream sha256 of each, writes the two trimmed files (ACVP: only the ML-DSA-44 groups;
      CIP: only the ML-DSA-44 verification vectors, in their order), then checks their pinned sha256.
Any failed check exits 1 with a message. Standard library only."""
import hashlib, json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "official.json")
TRIM = {"ACVP": os.path.join(HERE, "acvp-sigver-ml-dsa-44.json"), "CIP": os.path.join(HERE, "cip0206-ml-dsa-44.json")}
ACVP = "usnistgov/ACVP-Server@c719d09ba78c58c8a2083f0967c23fafb2e088bc"
CIP = "cardano-foundation/CIPs PR #1300 @ 5e7cbd7e8adeb9435bd584040b93a4905fd9acaf"
UPSTREAM_PINS = {
    "ACVP": "4854f7925098fab1a5d934ad9d18c7173588257fded326749977630d5fe9173a",
    "CIP": "3239cfef5469e1c8420dcaf8a2e383ae54215c02b776ed4ce4a3093999ce629d",
}
TRIM_PINS = {
    "ACVP": "e285affeb3f8901be959feab702016d21f58c1f86921a2a378e63533d947eb81",
    "CIP": "628064e8d844162a357d561c17913c8083befa944aca8957015b3e9451771aef",
}
PK_LEN, SIG_LEN = 1312, 2420
CIP_PK_HEADER, CIP_SIG_HEADER = "01000101", "01000102"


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


def trim(acvp_path, cip_path):
    acvp = load(acvp_path, UPSTREAM_PINS["ACVP"], "upstream ACVP file " + acvp_path)
    cip = load(cip_path, UPSTREAM_PINS["CIP"], "upstream CIP file " + cip_path)
    groups = [g for g in acvp["testGroups"] if g["parameterSet"] == "ML-DSA-44"]
    check(sum(len(g["tests"]) for g in groups) == 60, "expected 60 ML-DSA-44 sigVer cases")
    dump(TRIM["ACVP"], {**{k: v for k, v in acvp.items() if k != "testGroups"}, "testGroups": groups})
    ver = [e for e in cip["verification"]
           if e["builtin"] == "verifyMlDsaSignature" and e["publicKey"].lower().startswith(CIP_PK_HEADER)
           and e["signature"].lower().startswith(CIP_SIG_HEADER)]
    check(len(ver) >= 3, "expected the ML-DSA-44 verification vectors")
    dump(TRIM["CIP"], {"description": cip["description"], "message": cip["message"], "verification": ver})
    print("extract.py: wrote %s and %s" % (TRIM["ACVP"], TRIM["CIP"]))


def acvp_case(doc, tc_id, reason):
    """The ML-DSA-44 external pure empty-context case tc_id, expected False, with the given reason."""
    for g in doc["testGroups"]:
        for t in g["tests"]:
            if t["tcId"] == tc_id:
                check(g["parameterSet"] == "ML-DSA-44", "tcId %d is %s" % (tc_id, g["parameterSet"]))
                check(g["signatureInterface"] == "external" and g["preHash"] == "pure", "tcId %d is not external pure" % tc_id)
                check(t["context"] == "" and t["hashAlg"] == "none", "tcId %d has a context or a hash" % tc_id)
                check(t["testPassed"] is False and t["reason"].strip() == reason, "tcId %d: %r" % (tc_id, t["reason"]))
                return g, t
    fail("no tcId %d" % tc_id)


def extract():
    acvp, cip = load(TRIM["ACVP"], TRIM_PINS["ACVP"], TRIM["ACVP"]), load(TRIM["CIP"], TRIM_PINS["CIP"], TRIM["CIP"])
    sv = "%s gen-val/json-files/ML-DSA-sigVer-FIPS204/internalProjection.json" % ACVP
    vectors = []
    for tc, reason in [(2, "modified signature - z"), (6, "modified signature - commitment")]:
        g, t = acvp_case(acvp, tc, reason)
        pk, msg, sig = t["pk"].lower(), t["message"].lower(), t["signature"].lower()
        check(len(pk) == 2 * PK_LEN and len(sig) == 2 * SIG_LEN, "tcId %d has a wrong length" % tc)
        vectors.append({"name": "acvp%d" % tc, "source": "%s tgId %d tcId %d" % (sv, g["tgId"], tc),
                        "pk": pk, "msg": msg, "sig": sig, "valid": False})
    for i, expected in [(0, True), (1, False), (2, False)]:
        e = cip["verification"][i]
        check(e["builtin"] == "verifyMlDsaSignature" and e["expected"] is expected, "verification[%d]" % i)
        pk, sig = e["publicKey"].lower(), e["signature"].lower()
        check(pk.startswith(CIP_PK_HEADER) and sig.startswith(CIP_SIG_HEADER), "verification[%d] header" % i)
        pk, sig = pk[len(CIP_PK_HEADER):], sig[len(CIP_SIG_HEADER):]
        check(len(pk) == 2 * PK_LEN and len(sig) == 2 * SIG_LEN, "verification[%d] length" % i)
        vectors.append({"name": "cip0206.v%d" % i, "source": "%s CIP-0206/test-vectors.json verification[%d]" % (CIP, i),
                        "pk": pk, "msg": e["message"].lower(), "sig": sig, "valid": expected})
    dump(OUT, {"vectors": vectors})
    print("extract.py: wrote %d vectors to %s" % (len(vectors), OUT))


def main(argv):
    if len(argv) == 1:
        extract()
    elif len(argv) == 4 and argv[1] == "trim":
        trim(argv[2], argv[3])
        extract()
    else:
        sys.stderr.write(__doc__ + "\n")
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
