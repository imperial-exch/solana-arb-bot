//! JWT auth flow.
//!
//! 1. `POST /mobile/connect` with a wallet-signed message, returns a code.
//! 2. `POST /mobile/exchange` with the code, returns the JWT.
//! 3. `POST /mobile/revoke` (Bearer JWT) to revoke on shutdown.

use crate::reads::decode;
use crate::types::*;
use crate::{Client, Jwt, Result};

impl Client {
    pub fn connect_message(wallet: &str, nonce: &str) -> String {
        format!("imperial:mobile-connect:{wallet}:{nonce}")
    }

    pub async fn mobile_connect(
        &self,
        wallet: &str,
        message: &str,
        signature_b58: &str,
    ) -> Result<MobileConnectResponse> {
        let url = self.url("/api/v1/mobile/connect")?;
        let body = MobileConnectRequest {
            wallet: wallet.to_string(),
            message: message.to_string(),
            signature: signature_b58.to_string(),
        };
        let resp = self.http().post(url).json(&body).send().await?;
        decode(resp).await
    }

    pub async fn mobile_exchange(&self, code: &str) -> Result<MobileExchangeResponse> {
        let url = self.url("/api/v1/mobile/exchange")?;
        let body = MobileExchangeRequest {
            code: code.to_string(),
        };
        let resp = self.http().post(url).json(&body).send().await?;
        let out: MobileExchangeResponse = decode(resp).await?;
        self.set_jwt(Jwt {
            token: out.jwt.clone(),
            expires_at_unix: out.expires_at,
        })
        .await;
        Ok(out)
    }

    pub async fn mobile_revoke(&self) -> Result<()> {
        let url = self.url("/api/v1/mobile/revoke")?;
        let mut req = self.http().post(url);
        if let Some(jwt) = self.jwt().await {
            req = req.bearer_auth(jwt.token);
        }
        let resp = req.send().await?;
        let _: serde_json::Value = decode(resp).await?;
        Ok(())
    }
}
