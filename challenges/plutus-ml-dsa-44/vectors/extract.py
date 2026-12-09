"""Extract the five official ML-DSA-44 vectors into official.json (next to this file; see SOURCE.md).

usage: python3 -I extract.py [ACVP [CIP]]
  ACVP  ACVP-Server gen-val/json-files/ML-DSA-sigVer-FIPS204/internalProjection.json
        (default: acvp-sigver-internalProjection.json next to this file)
  CIP   CIP-0206/test-vectors.json at cardano-foundation/CIPs PR #1300's head
        (default: cip0206-test-vectors.json next to this file)
Each file must have its pinned sha256 (exit 1 otherwise). Standard library only."""
import hashlib, json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "official.json")
ACVP = "usnistgov/ACVP-Server@c719d09ba78c58c8a2083f0967c23fafb2e088bc"
CIP = "cardano-foundation/CIPs PR #1300 @ 5e7cbd7e8adeb9435bd584040b93a4905fd9acaf"
PINS = {
    "ACVP": "4854f7925098fab1a5d934ad9d18c7173588257fded326749977630d5fe9173a",
    "CIP": "3239cfef5469e1c8420dcaf8a2e383ae54215c02b776ed4ce4a3093999ce629d",
}
PK_LEN, SIG_LEN = 1312, 2420
CIP_PK_HEADER, CIP_SIG_HEADER = "01000101", "01000102"


def load(role, path):
    with open(path, "rb") as f:
        raw = f.read()
    got = hashlib.sha256(raw).hexdigest()
    if got != PINS[role]:
        sys.stderr.write("extract.py: %s %s has sha256 %s, not the pinned %s\n" % (role, path, got, PINS[role]))
        sys.exit(1)
    return json.loads(raw)


def acvp_case(doc, tc_id, reason):
    """The ML-DSA-44 external pure empty-context case tc_id, expected False, with the given reason."""
    for g in doc["testGroups"]:
        for t in g["tests"]:
            if t["tcId"] == tc_id:
                assert g["parameterSet"] == "ML-DSA-44", g["parameterSet"]
                assert g["signatureInterface"] == "external" and g["preHash"] == "pure", g["tgId"]
                assert t["context"] == "" and t["hashAlg"] == "none", tc_id
                assert t["testPassed"] is False and t["reason"].strip() == reason, t["reason"]
                return g, t
    raise SystemExit("extract.py: no tcId %d" % tc_id)


def main(argv):
    if len(argv) > 3:
        sys.stderr.write("usage: python3 -I extract.py [ACVP [CIP]]\n")
        return 2
    acvp_path = argv[1] if len(argv) > 1 else os.path.join(HERE, "acvp-sigver-internalProjection.json")
    cip_path = argv[2] if len(argv) > 2 else os.path.join(HERE, "cip0206-test-vectors.json")
    acvp, cip = load("ACVP", acvp_path), load("CIP", cip_path)
    sv = "%s gen-val/json-files/ML-DSA-sigVer-FIPS204/internalProjection.json" % ACVP
    vectors = []

    for tc, reason in [(2, "modified signature - z"), (6, "modified signature - commitment")]:
        g, t = acvp_case(acvp, tc, reason)
        pk, msg, sig = t["pk"].lower(), t["message"].lower(), t["signature"].lower()
        assert len(pk) == 2 * PK_LEN and len(sig) == 2 * SIG_LEN, tc
        vectors.append({"name": "acvp%d" % tc, "source": "%s tgId %d tcId %d" % (sv, g["tgId"], tc),
                        "pk": pk, "msg": msg, "sig": sig, "valid": False})

    for i, expected in [(0, True), (1, False), (2, False)]:
        e = cip["verification"][i]
        assert e["expected"] is expected, i
        pk, sig = e["publicKey"].lower(), e["signature"].lower()
        assert pk.startswith(CIP_PK_HEADER) and sig.startswith(CIP_SIG_HEADER), i
        pk, sig = pk[len(CIP_PK_HEADER):], sig[len(CIP_SIG_HEADER):]
        assert len(pk) == 2 * PK_LEN and len(sig) == 2 * SIG_LEN, i
        vectors.append({"name": "cip0206.v%d" % i, "source": "%s CIP-0206/test-vectors.json verification[%d]" % (CIP, i),
                        "pk": pk, "msg": e["message"].lower(), "sig": sig, "valid": expected})

    with open(OUT, "w", encoding="ascii", newline="\n") as f:
        json.dump({"vectors": vectors}, f, indent=1)
        f.write("\n")
    print("extract.py: wrote %d vectors to %s" % (len(vectors), OUT))
    return 0


sys.exit(main(sys.argv))
