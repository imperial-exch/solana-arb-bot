//! Solana keypair loading and ed25519 signing for Imperial's `mobile/connect`.
//!
//! Imperial expects:
//!   message:   `imperial:mobile-connect:{wallet}:{nonce}`
//!   signature: base58-encoded ed25519 signature over `message`
//!
//! This crate intentionally has no async or HTTP — it just signs.

use std::fs;
use std::path::Path;
use thiserror::Error;

use solana_sdk::signature::{Keypair, Signer as _};

#[derive(Debug, Error)]
pub enum SignerError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("decode error: {0}")]
    Decode(#[from] serde_json::Error),
    #[error("invalid keypair file: {0}")]
    InvalidKeypair(String),
}

pub struct WalletSigner {
    keypair: Keypair,
}

impl WalletSigner {
    /// Load a Solana keypair from the standard `id.json` byte-array format.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, SignerError> {
        let raw = fs::read_to_string(path)?;
        let bytes: Vec<u8> = serde_json::from_str(&raw)?;
        let keypair = Keypair::try_from(bytes.as_slice())
            .map_err(|e| SignerError::InvalidKeypair(e.to_string()))?;
        Ok(Self { keypair })
    }

    pub fn pubkey_b58(&self) -> String {
        self.keypair.pubkey().to_string()
    }

    /// Returns `(message, signature_b58, nonce)` ready for `/mobile/connect`.
    pub fn sign_connect_message(&self) -> (String, String, String) {
        let nonce = uuid::Uuid::new_v4().to_string();
        let wallet = self.pubkey_b58();
        let message = format!("imperial:mobile-connect:{wallet}:{nonce}");
        let sig = self.keypair.sign_message(message.as_bytes());
        let sig_b58 = bs58::encode(sig.as_ref()).into_string();
        (message, sig_b58, nonce)
    }
}
