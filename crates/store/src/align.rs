//! Alignment methods for the app: each takes a file against the primary and returns a time map (see
//! [`tlmbench_core::timemap`]) with how well it fits. The map takes the file's own clock to the shared timeline,
//! which is the primary's clock through the primary's own map. The methods themselves are in [`crate::align_core`], which
//! the browser's core shares; here they get the events in the cache and the estimator plugins.

use std::path::Path;
use std::sync::{Arc, RwLock};

use tlmbench_core::Recording;
use tlmbench_core::timemap::TimeMap;

pub use crate::align_core::{Aligned, Method, PLUGIN_SAMPLES, PluginEstimate, Series};
use crate::align_core::{Side, plugin_input, plugin_result, starts};
use crate::{Error, Opened, Result, events};

/// Custom alignment code (a WASM component, see the `tlmbench-plugin` crate). The core decimates each channel to at
/// most [`PLUGIN_SAMPLES`] samples and hands over only the channels `needs` names; the reference's times are on the
/// shared timeline and the target's on its own clock. `hint` is the starts-aligned map.
pub trait EstimatorPlugin: Send + Sync + std::fmt::Debug {
    fn name(&self) -> &str;
    fn needs(&self, params: &str) -> std::result::Result<Vec<String>, String>;
    fn estimate(
        &self,
        reference: &[Series],
        target: &[Series],
        hint: &TimeMap,
        params: &str,
    ) -> std::result::Result<PluginEstimate, String>;
}

static ESTIMATORS: RwLock<Vec<Arc<dyn EstimatorPlugin>>> = RwLock::new(Vec::new());

/// Replaces the list of estimator plugins.
pub fn set_estimators(list: Vec<Arc<dyn EstimatorPlugin>>) {
    *ESTIMATORS.write().unwrap() = list;
}

pub fn estimators() -> Vec<Arc<dyn EstimatorPlugin>> {
    ESTIMATORS.read().unwrap().clone()
}

/// `reference` with its map `rmap` is the primary; `target` is lined up against it.
pub fn estimate(root: &Path, reference: &Opened, rmap: &TimeMap, target: &Opened, method: &Method) -> Result<Aligned> {
    let list = |o: &Opened| -> std::result::Result<Vec<(String, i64)>, String> {
        let l = events::list(root, o.identity()).map_err(|e| e.to_string())?;
        Ok(l.into_iter().map(|e| (e.name, e.start.parse::<i64>().unwrap_or(0))).collect())
    };
    let (revents, tevents) = (|| list(reference), || list(target));
    let r = Side { rec: reference.recording(), events: &revents };
    let t = Side { rec: target.recording(), events: &tevents };
    match method {
        Method::Plugin { name, params } => by_plugin(&r, rmap, &t, name, params),
        _ => crate::align_core::estimate(&r, rmap, &t, method),
    }
    .map_err(Error::Invalid)
}

fn by_plugin(
    r: &Side<dyn Recording + '_>,
    rmap: &TimeMap,
    t: &Side<dyn Recording + '_>,
    name: &str,
    params: &str,
) -> std::result::Result<Aligned, String> {
    let plugin = estimators()
        .into_iter()
        .find(|p| p.name() == name)
        .ok_or_else(|| format!("No alignment plugin named {name} (Settings › Plugins lists them)"))?;
    let wanted = plugin.needs(params).map_err(|e| format!("{name}: {e}"))?;
    let hint = starts(r.rec, rmap, t.rec)?;
    let (rs, ts) = (plugin_input(r.rec, Some(rmap), &wanted)?, plugin_input(t.rec, None, &wanted)?);
    let e = plugin.estimate(&rs, &ts, &hint, params).map_err(|e| format!("{name}: {e}"))?;
    plugin_result(name, e)
}
