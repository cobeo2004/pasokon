//! The host clipboard implementation used by a real server.

use std::sync::Arc;

use crate::daemon::desktop::clipboard::HostClipboard;

pub(crate) fn default_clipboard() -> Arc<HostClipboard> {
    #[cfg(feature = "testing")]
    {
        Arc::new(HostClipboard::missing())
    }
    #[cfg(not(feature = "testing"))]
    {
        Arc::new(HostClipboard::default())
    }
}
