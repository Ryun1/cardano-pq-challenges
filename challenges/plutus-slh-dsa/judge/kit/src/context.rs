//! A mock Plutus V3 `ScriptContext` for a spending validator, as Data.
//!
//! The judge builds these itself (from a seed, in the challenge's
//! `harness::iface::wrapper_cases`); nothing in them comes from a submission.
//! Field order and constructor tags follow the V3 ledger API
//! (`PlutusLedgerApi.V3.Contexts`): `ScriptContext = Constr 0 [txInfo,
//! redeemer, scriptInfo]`, a 16-field `TxInfo`, and `SpendingScript = Constr 1
//! [outRef, Maybe datum]`. `Maybe` is `Just x = Constr 0 [x]`, `Nothing =
//! Constr 1 []`; a `TxId` is a plain bytestring (V3 derives its Data newtype).
//!
//! A mock, not a node's context: [`SpendContext::minimal`] spends `own_ref`
//! (an all-zero `TxId`, index 0) while `txInfoInputs` is empty (a node always
//! lists the spent input there, with its `TxOut` and datum),
//! `txInfoRedeemers` is empty (a node holds `Spending own_ref` → the redeemer
//! there), the fee is 0 and the transaction id all zeros. A fee measured on it
//! is the script part of the fee for that wrapper on that mock, not a
//! transaction's fee (which also pays `minFeeA` × size + `minFeeB`).

use crate::data;
use num_bigint::BigInt;
use uplc::PlutusData;

/// A transaction output reference: `Constr 0 [B tx_id, I index]`.
#[derive(Debug, Clone, PartialEq)]
pub struct OutRef {
    pub tx_id: [u8; 32],
    pub index: u64,
}

/// `PubKeyCredential = Constr 0 [B hash]`, `ScriptCredential = Constr 1 [B hash]`.
#[derive(Debug, Clone, PartialEq)]
pub enum Credential {
    PubKey([u8; 28]),
    Script([u8; 28]),
}

/// `Constr 0 [payment credential, Maybe (StakingHash credential)]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Address {
    pub payment: Credential,
    pub stake: Option<Credential>,
}

/// `NoOutputDatum = Constr 0 []`, `OutputDatumHash = Constr 1 [B]`,
/// `OutputDatum = Constr 2 [d]`.
#[derive(Debug, Clone, PartialEq)]
pub enum OutDatum {
    None,
    Hash([u8; 32]),
    Inline(PlutusData),
}

/// `Constr 0 [address, value, datum, Nothing]` (no reference script); the
/// value holds lovelace only: `Map [(B "", Map [(B "", I lovelace)])]`.
#[derive(Debug, Clone, PartialEq)]
pub struct TxOut {
    pub address: Address,
    pub lovelace: u64,
    pub datum: OutDatum,
}

/// What a spending validator sees: the transaction, its redeemer and the
/// input it is spending.
#[derive(Debug, Clone, PartialEq)]
pub struct SpendContext {
    pub tx_id: [u8; 32],
    pub inputs: Vec<(OutRef, TxOut)>,
    pub outputs: Vec<TxOut>,
    pub fee: u64,
    pub signatories: Vec<[u8; 28]>,
    pub own_ref: OutRef,
    pub datum: Option<PlutusData>,
    pub redeemer: PlutusData,
}

fn int(i: u64) -> PlutusData {
    data::int(&BigInt::from(i))
}

fn just(d: PlutusData) -> PlutusData {
    data::constr(0, vec![d])
}

fn nothing() -> PlutusData {
    data::constr(1, vec![])
}

fn credential_data(c: &Credential) -> PlutusData {
    match c {
        Credential::PubKey(h) => data::constr(0, vec![data::bytes(h)]),
        Credential::Script(h) => data::constr(1, vec![data::bytes(h)]),
    }
}

fn address_data(a: &Address) -> PlutusData {
    let stake = match &a.stake {
        // StakingHash credential = Constr 0 [credential]
        Some(c) => just(data::constr(0, vec![credential_data(c)])),
        None => nothing(),
    };
    data::constr(0, vec![credential_data(&a.payment), stake])
}

/// `Constr 0 [B tx_id, I index]`.
pub fn out_ref_data(r: &OutRef) -> PlutusData {
    data::constr(0, vec![data::bytes(&r.tx_id), int(r.index)])
}

/// `Constr 0 [address, value, datum, Nothing]`.
pub fn tx_out_data(o: &TxOut) -> PlutusData {
    let value = data::map(vec![(
        data::bytes(&[]),
        data::map(vec![(data::bytes(&[]), int(o.lovelace))]),
    )]);
    let datum = match &o.datum {
        OutDatum::None => data::constr(0, vec![]),
        OutDatum::Hash(h) => data::constr(1, vec![data::bytes(h)]),
        OutDatum::Inline(d) => data::constr(2, vec![d.clone()]),
    };
    data::constr(0, vec![address_data(&o.address), value, datum, nothing()])
}

/// The validity range (-∞, +∞), both ends closed:
/// `Interval = Constr 0 [LowerBound, UpperBound]`, a bound `Constr 0
/// [extended, closure]`, `NegInf = Constr 0 []`, `PosInf = Constr 2 []`,
/// `True = Constr 1 []`.
fn always() -> PlutusData {
    let closed = || data::constr(1, vec![]);
    data::constr(
        0,
        vec![
            data::constr(0, vec![data::constr(0, vec![]), closed()]),
            data::constr(0, vec![data::constr(2, vec![]), closed()]),
        ],
    )
}

impl SpendContext {
    /// Constr 0 [TxInfo (16 fields: inputs, reference inputs [], outputs, I fee, mint Map [], certs [], withdrawals Map [],
    /// valid range (-inf, +inf) closed, signatories, redeemers Map [], datums Map [], B tx_id, votes Map [], proposals [],
    /// current treasury Nothing, donation Nothing), redeemer, SpendingScript = Constr 1 [own_ref, Maybe datum]]
    pub fn to_data(&self) -> PlutusData {
        let inputs = self
            .inputs
            .iter()
            .map(|(r, o)| data::constr(0, vec![out_ref_data(r), tx_out_data(o)]))
            .collect();
        let tx_info = data::constr(
            0,
            vec![
                data::list(inputs),
                data::list(vec![]),
                data::list(self.outputs.iter().map(tx_out_data).collect()),
                int(self.fee),
                data::map(vec![]),
                data::list(vec![]),
                data::map(vec![]),
                always(),
                data::list(self.signatories.iter().map(|s| data::bytes(s)).collect()),
                data::map(vec![]),
                data::map(vec![]),
                data::bytes(&self.tx_id),
                data::map(vec![]),
                data::list(vec![]),
                nothing(),
                nothing(),
            ],
        );
        let datum = self.datum.clone().map_or_else(nothing, just);
        let script_info = data::constr(1, vec![out_ref_data(&self.own_ref), datum]);
        data::constr(0, vec![tx_info, self.redeemer.clone(), script_info])
    }

    /// tx_id and own_ref.tx_id all zero, index 0, no inputs/outputs/signatories, fee 0.
    pub fn minimal(datum: Option<PlutusData>, redeemer: PlutusData) -> Self {
        SpendContext {
            tx_id: [0; 32],
            inputs: vec![],
            outputs: vec![],
            fee: 0,
            signatories: vec![],
            own_ref: OutRef {
                tx_id: [0; 32],
                index: 0,
            },
            datum,
            redeemer,
        }
    }
}

/// The CBOR the builtin serialiseData produces (uplc::plutus_data_to_bytes), for challenges that sign over context parts.
pub fn serialise_data(d: &PlutusData) -> Vec<u8> {
    uplc::plutus_data_to_bytes(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields_of(d: &PlutusData) -> Vec<PlutusData> {
        match d {
            PlutusData::Constr(c) => c.fields.iter().cloned().collect(),
            other => panic!("not a constr: {other:?}"),
        }
    }

    #[test]
    fn the_minimal_spending_context_has_the_v3_shape() {
        let d = SpendContext::minimal(Some(data::int(&2.into())), data::int(&3.into())).to_data();
        // ScriptContext = Constr 0 [txInfo, redeemer, scriptInfo]; txInfo = Constr 0 with 16 fields; scriptInfo = Constr 1 [outref, Constr 0 [I 2]]
        assert_eq!(fields_of(&d).len(), 3);
        assert_eq!(fields_of(&fields_of(&d)[0]).len(), 16);
        assert_eq!(fields_of(&d)[1], data::int(&3.into()));
        assert_eq!(
            fields_of(&d)[2],
            data::constr(
                1,
                vec![
                    data::constr(0, vec![data::bytes(&[0; 32]), data::int(&0.into())]),
                    data::constr(0, vec![data::int(&2.into())])
                ]
            )
        );
    }

    #[test]
    fn every_part_has_its_v3_encoding() {
        let d = SpendContext::minimal(None, data::constr(0, vec![])).to_data();
        let info = fields_of(&fields_of(&d)[0]);
        // TxInfo's empty collections, fee, range, tx id and the two Nothings.
        assert_eq!(info[0], data::list(vec![]));
        assert_eq!(info[3], data::int(&0.into()));
        assert_eq!(info[4], data::map(vec![]));
        // Interval [LowerBound NegInf True, UpperBound PosInf True].
        let (neg_inf, pos_inf, closed) = (
            data::constr(0, vec![]),
            data::constr(2, vec![]),
            data::constr(1, vec![]),
        );
        assert_eq!(
            info[7],
            data::constr(
                0,
                vec![
                    data::constr(0, vec![neg_inf, closed.clone()]),
                    data::constr(0, vec![pos_inf, closed])
                ]
            )
        );
        assert_eq!(info[11], data::bytes(&[0; 32]));
        assert_eq!(info[14], data::constr(1, vec![]));
        assert_eq!(info[15], data::constr(1, vec![]));
        // No datum: Maybe datum = Nothing.
        assert_eq!(fields_of(&fields_of(&d)[2])[1], data::constr(1, vec![]));

        let out = TxOut {
            address: Address {
                payment: Credential::Script([7; 28]),
                stake: Some(Credential::PubKey([8; 28])),
            },
            lovelace: 2_000_000,
            datum: OutDatum::Inline(data::int(&5.into())),
        };
        assert_eq!(
            tx_out_data(&out),
            data::constr(
                0,
                vec![
                    data::constr(
                        0,
                        vec![
                            data::constr(1, vec![data::bytes(&[7; 28])]),
                            data::constr(
                                0,
                                vec![data::constr(
                                    0,
                                    vec![data::constr(0, vec![data::bytes(&[8; 28])])]
                                )]
                            ),
                        ]
                    ),
                    data::map(vec![(
                        data::bytes(&[]),
                        data::map(vec![(data::bytes(&[]), data::int(&2_000_000.into()))])
                    )]),
                    data::constr(2, vec![data::int(&5.into())]),
                    data::constr(1, vec![]),
                ]
            )
        );
        let r = OutRef {
            tx_id: [1; 32],
            index: 3,
        };
        let full = SpendContext {
            inputs: vec![(r.clone(), out.clone())],
            outputs: vec![out.clone()],
            signatories: vec![[9; 28]],
            fee: 170_000,
            ..SpendContext::minimal(None, data::int(&1.into()))
        }
        .to_data();
        let info = fields_of(&fields_of(&full)[0]);
        // TxInInfo = Constr 0 [outRef, txOut].
        assert_eq!(
            info[0],
            data::list(vec![data::constr(
                0,
                vec![out_ref_data(&r), tx_out_data(&out)]
            )])
        );
        assert_eq!(
            out_ref_data(&r),
            data::constr(0, vec![data::bytes(&[1; 32]), data::int(&3.into())])
        );
        assert_eq!(info[2], data::list(vec![tx_out_data(&out)]));
        assert_eq!(info[3], data::int(&170_000.into()));
        assert_eq!(info[8], data::list(vec![data::bytes(&[9; 28])]));
    }

    #[test]
    fn the_minimal_context_leaves_out_what_a_node_fills_in() {
        // What the README and THREAT_MODEL say the mock leaves out: the
        // spent input is not in txInfoInputs, txInfoRedeemers is empty, the
        // fee is 0 and every transaction id is zero.
        let d = SpendContext::minimal(Some(data::int(&2.into())), data::int(&3.into())).to_data();
        let info = fields_of(&fields_of(&d)[0]);
        assert_eq!(info[0], data::list(vec![])); // inputs: own_ref not listed
        assert_eq!(info[9], data::map(vec![])); // redeemers
        assert_eq!(info[3], data::int(&0.into())); // fee
        assert_eq!(info[11], data::bytes(&[0; 32])); // tx id
        let own = fields_of(&fields_of(&d)[2]);
        assert_eq!(
            own[0],
            out_ref_data(&OutRef {
                tx_id: [0; 32],
                index: 0
            })
        );
    }

    #[test]
    fn serialise_data_is_the_builtins_encoding() {
        // The evaluator's own `serialiseData` on the same Data, compared byte
        // for byte: big integers either side of ±2^64, a 65-byte bytestring
        // (chunked), nested lists and maps, constructors 0, 7 and 200 (tags
        // 121, 1280 and the general form 102), and a whole context.
        use crate::costs::mainnet;
        use crate::eval::{evaluate, Outcome};
        let c = mainnet().unwrap();
        let src = "(program 1.1.0 (lam d [(builtin serialiseData) d]))";
        let p = uplc::parser::program(src).unwrap().to_debruijn().unwrap();
        let p =
            crate::program::read_program(hex::encode(p.to_flat().unwrap()).as_bytes(), &c).unwrap();
        let big = BigInt::from(1u8) << 64;
        let d = data::constr(
            200,
            vec![
                data::int(&big),
                data::int(&-(big.clone() + BigInt::from(1u8))),
                data::int(&(big - BigInt::from(1u8))),
                data::bytes(&[7; 65]),
                data::list(vec![
                    data::constr(7, vec![data::int(&(-1).into())]),
                    data::map(vec![(data::bytes(&[]), data::list(vec![]))]),
                ]),
                data::constr(0, vec![]),
            ],
        );
        let ctx = SpendContext {
            inputs: vec![(
                OutRef {
                    tx_id: [1; 32],
                    index: 3,
                },
                TxOut {
                    address: Address {
                        payment: Credential::Script([7; 28]),
                        stake: Some(Credential::PubKey([8; 28])),
                    },
                    lovelace: 2_000_000,
                    datum: OutDatum::Inline(d.clone()),
                },
            )],
            ..SpendContext::minimal(Some(d.clone()), data::int(&5.into()))
        }
        .to_data();
        for value in [d, ctx, data::constr(0, vec![data::int(&1.into())])] {
            let e = evaluate(&p, std::slice::from_ref(&value), &c, c.eval_cap()).unwrap();
            assert_eq!(e.outcome, Outcome::Bytes(serialise_data(&value)));
        }
        // The canonical forms: non-empty arrays indefinite, empty ones and
        // maps definite.
        assert_eq!(
            serialise_data(&data::constr(0, vec![data::int(&1.into())])),
            vec![0xd8, 0x79, 0x9f, 0x01, 0xff]
        );
        assert_eq!(
            serialise_data(&data::constr(0, vec![])),
            vec![0xd8, 0x79, 0x80]
        );
        assert_eq!(serialise_data(&data::map(vec![])), vec![0xa0]);
    }
}
