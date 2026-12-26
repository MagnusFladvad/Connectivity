//! The password proof, checked by the server's half of `proton-srp`.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use proton_crypto::{PasswordProof, PasswordQuestion};
use proton_srp::{
    RPGPVerifier, SRPAuth, ServerClientProof, ServerClientVerifier, ServerInteraction,
};

/// A modulus signed by Proton, from the tests of `proton-srp`.
const MODULUS: &str = include_str!("data/srp_modulus.asc");

/// A server that knows `password`, its salt, and what it asks.
fn server(password: &str) -> (ServerInteraction, String, String) {
    let verifier = SRPAuth::generate_verifier_with_pgp(password, None, MODULUS).expect("verifier");
    let salt = BASE64.encode(verifier.salt);
    let verifier = ServerClientVerifier::new_with_bytes(verifier.verifier.to_vec());
    let mut server =
        ServerInteraction::new_with_modulus_extractor(&RPGPVerifier::default(), MODULUS, &verifier)
            .expect("a server");
    let ephemeral = server.generate_challenge().encode_b64();
    (server, salt, ephemeral)
}

fn proof(password: &str, salt: &str, ephemeral: &str) -> PasswordProof {
    let question = PasswordQuestion {
        version: 4,
        salt,
        modulus: MODULUS,
        server_ephemeral: ephemeral,
    };
    PasswordProof::new("test", password, question).expect("a proof")
}

fn sent(proof: &PasswordProof) -> ServerClientProof {
    ServerClientProof::new(proof.client_ephemeral(), proof.client_proof()).expect("readable")
}

#[test]
fn the_right_password_convinces_both_sides() {
    let (mut server, salt, ephemeral) = server("right");
    let proof = proof("right", &salt, &ephemeral);
    let answer = server.verify_proof(&sent(&proof)).expect("accepted");
    assert!(proof.proves_server(&answer.encode_b64()));
    assert!(!proof.proves_server(&BASE64.encode([0; 256])));
    assert!(!proof.proves_server(""));
}

#[test]
fn a_wrong_password_is_refused() {
    let (mut server, salt, ephemeral) = server("right");
    let proof = proof("wrong", &salt, &ephemeral);
    assert!(server.verify_proof(&sent(&proof)).is_err());
}

#[test]
fn a_question_that_is_not_protons_is_not_answered() {
    let (_, salt, ephemeral) = server("right");
    let good = PasswordQuestion {
        version: 4,
        salt: &salt,
        modulus: MODULUS,
        server_ephemeral: &ephemeral,
    };
    // Another modulus under Proton's signature.
    let forged = MODULUS.replacen("==\n", "AA==\n", 1).replacen('W', "X", 1);
    assert_ne!(forged, MODULUS);
    for bad in [
        PasswordQuestion {
            modulus: &forged,
            ..good
        },
        PasswordQuestion { version: 9, ..good },
        PasswordQuestion { salt: "?", ..good },
        PasswordQuestion {
            server_ephemeral: "",
            ..good
        },
    ] {
        assert!(PasswordProof::new("test", "right", bad).is_err());
    }
}
