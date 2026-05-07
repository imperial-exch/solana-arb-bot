//! JWT-authenticated trading endpoints. Filled in P3/P4.

use crate::reads::decode;
use crate::types::*;
use crate::{Client, Error, Result};

impl Client {
    async fn bearer(&self) -> Result<reqwest::RequestBuilder> {
        // placeholder builder; real impl wraps in `.bearer_auth(jwt.token)` per call.
        let _ = self.jwt().await.ok_or(Error::MissingJwt)?;
        unimplemented!("P3: per-method requests below add bearer_auth themselves")
    }

    pub async fn get_balances(&self) -> Result<MobileBalancesResponse> {
        let jwt = self.jwt().await.ok_or(Error::MissingJwt)?;
        let url = self.url("/api/v1/mobile/balances")?;
        let resp = self.http().get(url).bearer_auth(jwt.token).send().await?;
        decode(resp).await
    }

    pub async fn create_order(
        &self,
        req: &MobileCreateOrderRequest,
    ) -> Result<MobileOrderResponse> {
        let jwt = self.jwt().await.ok_or(Error::MissingJwt)?;
        let url = self.url("/api/v1/mobile/orders")?;
        let resp = self
            .http()
            .post(url)
            .bearer_auth(jwt.token)
            .json(req)
            .send()
            .await?;
        decode(resp).await
    }

    pub async fn create_order_batch(
        &self,
        req: &MobileCreateOrderBatchRequest,
    ) -> Result<MobileCreateOrderBatchResponse> {
        let jwt = self.jwt().await.ok_or(Error::MissingJwt)?;
        let url = self.url("/api/v1/mobile/orders/batch")?;
        let resp = self
            .http()
            .post(url)
            .bearer_auth(jwt.token)
            .json(req)
            .send()
            .await?;
        decode(resp).await
    }

    // P3: cancel_order, update_order, edit_collateral.
    #[allow(dead_code)]
    async fn _todo(&self) -> Result<()> {
        let _ = self.bearer().await?;
        Ok(())
    }
}
