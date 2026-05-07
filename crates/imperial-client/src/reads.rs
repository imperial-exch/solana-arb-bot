//! Public read endpoints (no auth required).

use crate::types::*;
use crate::{ApiError, Client, Error, Result};

impl Client {
    pub async fn get_funding_rates(&self) -> Result<UnifiedFundingRatesResponse> {
        self.get("/api/v1/funding-rates").await
    }

    pub async fn get_mark_prices(&self) -> Result<UnifiedMarkPricesResponse> {
        self.get("/api/v1/mark-prices").await
    }

    pub async fn get_priority_fee(&self) -> Result<PriorityFeeResponse> {
        self.get("/api/v1/priority-fee").await
    }

    pub async fn get_status(&self) -> Result<StatusResponse> {
        self.get("/api/v1/status").await
    }

    pub async fn get_phoenix_depth(&self) -> Result<PhoenixDepthResponse> {
        self.get("/api/v1/phoenix/depth").await
    }

    /// `GET /api/v1/route` — best-venue picker with cost breakdown.
    #[allow(clippy::too_many_arguments)]
    pub async fn get_route(
        &self,
        asset: &str,
        side: Side,
        notional_usd: f64,
        desired_leverage: f64,
        hold_hours: Option<f64>,
    ) -> Result<RouteResult> {
        let mut url = self.url("/api/v1/route")?;
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("asset", asset);
            q.append_pair(
                "side",
                match side {
                    Side::Long => "long",
                    Side::Short => "short",
                },
            );
            q.append_pair("notional", &notional_usd.to_string());
            q.append_pair("desiredLeverage", &desired_leverage.to_string());
            if let Some(h) = hold_hours {
                q.append_pair("holdHours", &h.to_string());
            }
        }
        let resp = self.http().get(url).send().await?;
        decode(resp).await
    }

    async fn get<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        let url = self.url(path)?;
        let resp = self.http().get(url).send().await?;
        decode(resp).await
    }
}

pub(crate) async fn decode<T: serde::de::DeserializeOwned>(resp: reqwest::Response) -> Result<T> {
    let status = resp.status();
    let body = resp.text().await?;
    if !status.is_success() {
        return Err(Error::Api(ApiError {
            status: status.as_u16(),
            body,
        }));
    }
    serde_json::from_str(&body).map_err(Error::from)
}
