"""Extract the six official SLH-DSA-SHA2-128s vectors into official.json (next to this file; see SOURCE.md).

usage: python3 -I extract.py SIGGEN SIGVER CIP
  SIGGEN  ACVP-Server gen-val/json-files/SLH-DSA-sigGen-FIPS205/internalProjection.json
  SIGVER  ACVP-Server gen-val/json-files/SLH-DSA-sigVer-FIPS205/internalProjection.json
  CIP     CIP-0206/test-vectors.json at cardano-foundation/CIPs PR #1300's head
Each file must have its pinned sha256 (exit 1 otherwise). Standard library only."""
import hashlib, json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "official.json")
ACVP = "usnistgov/ACVP-Server@c719d09ba78c58c8a2083f0967c23fafb2e088bc"
CIP = "cardano-foundation/CIPs PR #1300 @ 5e7cbd7e8adeb9435bd584040b93a4905fd9acaf"
PINS = {
    "SIGGEN": "88ebee9d9aa95a38cd4ecf6c0bb63668782c3af9a931acbcd6364f86e6693347",
    "SIGVER": "fc63f0985992bad1e68d24a74b3eec2b82199b4a94b06ba7195b61c44ec092d0",
    "CIP": "3239cfef5469e1c8420dcaf8a2e383ae54215c02b776ed4ce4a3093999ce629d",
}
PK_LEN, SIG_LEN, SK_LEN = 32, 7856, 64
CIP_PK_HEADER, CIP_SIG_HEADER = "01000401", "01000402"


def load(role, path):
    with open(path, "rb") as f:
        raw = f.read()
    got = hashlib.sha256(raw).hexdigest()
    if got != PINS[role]:
        sys.stderr.write("extract.py: %s %s has sha256 %s, not the pinned %s\n" % (role, path, got, PINS[role]))
        sys.exit(1)
    return json.loads(raw)


def acvp_case(doc, tc_id):
    """(group, test) for test case tc_id, the group a SLH-DSA-SHA2-128s external pure one."""
    for g in doc["testGroups"]:
        for t in g["tests"]:
            if t["tcId"] == tc_id:
                assert g["parameterSet"] == "SLH-DSA-SHA2-128s", g["parameterSet"]
                assert g["signatureInterface"] == "external" and g["preHash"] == "pure", g
                assert t["context"] == "" and t["hashAlg"] == "none", t["tcId"]
                return g, t
    raise SystemExit("extract.py: no tcId %d" % tc_id)


def acvp_entry(name, source, t, valid):
    pk, sk = t["pk"].lower(), t["sk"].lower()
    sig, msg = t["signature"].lower(), t["message"].lower()
    assert len(pk) == 2 * PK_LEN and len(sk) == 2 * SK_LEN and len(sig) == 2 * SIG_LEN, name
    assert sk[2 * 32:] == pk, "%s: sk does not end with pk" % name
    return {"name": name, "source": source, "pk": pk, "sk": sk, "msg": msg, "sig": sig, "valid": valid}


def main(argv):
    if len(argv) != 4:
        sys.stderr.write("usage: python3 -I extract.py SIGGEN SIGVER CIP\n")
        return 2
    siggen, sigver, cip = load("SIGGEN", argv[1]), load("SIGVER", argv[2]), load("CIP", argv[3])
    sg = "%s gen-val/json-files/SLH-DSA-sigGen-FIPS205/internalProjection.json" % ACVP
    sv = "%s gen-val/json-files/SLH-DSA-sigVer-FIPS205/internalProjection.json" % ACVP
    vectors = []

    g, t = acvp_case(siggen, 159)
    assert g["deterministic"] is True and "additionalRandomness" not in t
    vectors.append(acvp_entry("acvp-siggen-159", "%s tgId %d tcId 159" % (sg, g["tgId"]), t, True))

    g, t = acvp_case(siggen, 471)
    assert g["deterministic"] is False
    vectors.append(acvp_entry("acvp-siggen-471", "%s tgId %d tcId 471" % (sg, g["tgId"]), t, True))

    g, t = acvp_case(sigver, 266)
    assert t["testPassed"] is False and t["reason"] == "modified signature - SIGFORS", t.get("reason")
    vectors.append(acvp_entry("acvp-sigver-266", "%s tgId %d tcId 266" % (sv, g["tgId"]), t, False))

    for j, (i, expected) in enumerate([(9, True), (10, False), (11, False)]):
        e = cip["verification"][i]
        assert e["builtin"] == "verifySlhDsaSignature" and e["expected"] is expected, i
        pk, sig = e["publicKey"].lower(), e["signature"].lower()
        assert pk.startswith(CIP_PK_HEADER) and sig.startswith(CIP_SIG_HEADER), i
        pk, sig = pk[len(CIP_PK_HEADER):], sig[len(CIP_SIG_HEADER):]
        assert len(pk) == 2 * PK_LEN and len(sig) == 2 * SIG_LEN, i
        vectors.append({
            "name": "cip0206-%d" % j,
            "source": "%s CIP-0206/test-vectors.json verification[%d] (4-byte headers stripped)" % (CIP, i),
            "pk": pk, "sk": None, "msg": e["message"].lower(), "sig": sig, "valid": expected,
        })

    with open(OUT, "w", encoding="ascii") as f:
        json.dump({"vectors": vectors}, f, indent=1)
        f.write("\n")
    for v in vectors:
        print(v["name"], len(v["msg"]) // 2, v["valid"])
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
