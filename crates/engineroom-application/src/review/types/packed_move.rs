use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use shakmaty::{Move, Role, Square, uci::UciMove};
use std::{fmt, str::FromStr};

/// Bits 0..15 identify a standard UCI move. Only PGN replay knows the
/// moving and captured roles (3 bits each), castling and check flags.
/// Equality and the persisted representation use only the UCI identity.
#[derive(Clone, Copy, Debug)]
pub struct PackedMove(u32);

impl PackedMove {
    fn encode(uci: UciMove) -> Option<Self> {
        let UciMove::Normal {
            from,
            to,
            promotion,
        } = uci
        else {
            return None;
        };
        Some(Self(
            u32::from(from) | u32::from(to) << 6 | promotion.map_or(0, u32::from) << 12,
        ))
    }

    pub fn played(m: Move, check: bool) -> Self {
        let uci = Self::encode(UciMove::from_standard(m)).expect("standard chess move");
        Self(
            uci.0
                | u32::from(m.role()) << 15
                | m.capture().map_or(0, u32::from) << 18
                | u32::from(m.is_castle()) << 21
                | u32::from(check) << 22,
        )
    }
    pub fn uci(self) -> UciMove {
        UciMove::Normal {
            from: Square::new(self.0 & 63),
            to: Square::new((self.0 >> 6) & 63),
            promotion: Role::try_from((self.0 >> 12) & 7).ok(),
        }
    }
    pub fn is_capture(self) -> bool {
        self.0 & (7 << 18) != 0
    }
    pub fn is_check(self) -> bool {
        self.0 & (1 << 22) != 0
    }
    pub fn is_promotion(self) -> bool {
        self.0 & (7 << 12) != 0
    }
}
impl PartialEq for PackedMove {
    fn eq(&self, other: &Self) -> bool {
        self.0 & 0x7fff == other.0 & 0x7fff
    }
}
impl Eq for PackedMove {}
impl PartialEq<&str> for PackedMove {
    fn eq(&self, other: &&str) -> bool {
        other.parse::<Self>() == Ok(*self)
    }
}
impl FromStr for PackedMove {
    type Err = &'static str;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse()
            .ok()
            .and_then(Self::encode)
            .ok_or("invalid standard UCI move")
    }
}
impl fmt::Display for PackedMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.uci().fmt(f)
    }
}
impl Serialize for PackedMove {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for PackedMove {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Token;
        impl de::Visitor<'_> for Token {
            type Value = PackedMove;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a standard UCI move")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                v.parse().map_err(E::custom)
            }
        }
        d.deserialize_str(Token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::{core, types::PlayedMove};

    #[test]
    fn pv_wire_is_still_an_array_of_uci_strings() {
        assert_eq!(size_of::<PackedMove>(), 4);
        let json = r#"["e1g1","e8c8","e5d6","a7a8q","b2b1n","c7c8r","g2g1b"]"#;
        let moves: Vec<PackedMove> = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&moves).unwrap(), json);
        for bad in [r#""0000""#, r#""e2e4\nquit""#, r#""N@a1""#] {
            assert!(serde_json::from_str::<PackedMove>(bad).is_err());
        }
    }

    #[test]
    fn played_metadata_survives_legacy_json_and_en_passant() {
        let game = core::extract("1. e4 a6 2. e5 d5 3. exd6 *").unwrap();
        let capture = &game.moves[4];
        let json = serde_json::json!({"ply":5,"color":"w","san":"exd6","uci":"e5d6","fenBefore":capture.fen_before});
        let restored: PlayedMove = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(&restored).unwrap(), json);
        assert!(restored.uci.is_capture());
        assert_eq!(restored.uci.0, capture.uci.0);
        let game = core::extract("1. e4 e5 2. Bc4 Nc6 3. Qh5 Nf6 4. Qxf7# *").unwrap();
        let mate = &game.moves[6];
        let bytes = serde_json::to_vec(mate).unwrap();
        let restored: PlayedMove = serde_json::from_slice(&bytes).unwrap();
        assert!(restored.uci.is_check() && restored.uci.is_capture());
        assert_eq!(serde_json::to_vec(&restored).unwrap(), bytes);
    }

    #[test]
    fn every_square_pair_and_promotion_round_trips_without_aliases() {
        for from in Square::ALL {
            for to in Square::ALL {
                for promotion in [
                    None,
                    Some(Role::Knight),
                    Some(Role::Bishop),
                    Some(Role::Rook),
                    Some(Role::Queen),
                ] {
                    let uci = UciMove::Normal {
                        from,
                        to,
                        promotion,
                    };
                    let packed = uci.to_string().parse::<PackedMove>().unwrap();
                    assert_eq!(packed.uci(), uci);
                    assert_eq!(packed.is_promotion(), promotion.is_some());
                }
            }
        }
    }

    #[test]
    fn packed_flags_match_legal_moves_and_san_in_special_positions() {
        use shakmaty::Position;
        for fen in [
            "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
            "r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1",
            "1r5k/P7/8/8/8/8/8/4K3 w - - 0 1",
            "4k3/8/8/8/8/8/p7/1R5K b - - 0 1",
            "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 2",
        ] {
            let board = core::position(fen).unwrap();
            for m in board.legal_moves() {
                let san = shakmaty::san::SanPlus::from_move(board.clone(), m).to_string();
                let next = board.clone().play(m).unwrap();
                let packed = PackedMove::played(m, next.is_check());
                assert_eq!(packed.uci().to_move(&board).unwrap(), m);
                assert_eq!(packed.is_capture(), san.contains('x'));
                assert_eq!(packed.is_check(), san.ends_with(['+', '#']));
                assert_eq!(packed.is_promotion(), san.contains('='));
                assert_eq!((packed.0 >> 15) & 7, u32::from(m.role()));
                assert_eq!((packed.0 >> 21) & 1, u32::from(m.is_castle()));
                assert_eq!(packed, packed.to_string().parse::<PackedMove>().unwrap());
            }
        }
    }
}
