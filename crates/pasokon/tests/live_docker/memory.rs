use std::process::Command;
use std::time::Duration;

use pasokon::backend::SpaceBackend;
use pasokon::backend::cua::create::DESKTOP_IMAGE;

use crate::{contract, setup};

struct RemoveContainer {
    name: String,
}

impl RemoveContainer {
    fn remove(&self) {
        let _ = Command::new("docker")
            .args(["rm", "-f", &self.name])
            .output();
    }
}

impl Drop for RemoveContainer {
    fn drop(&mut self) {
        self.remove();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs Docker and a private CUA_HOME"]
async fn memory_reads_work_beside_a_restarting_container() {
    setup::with_live(|env| async move {
        let id = contract::random_space_id();
        let name = format!("pasokon-live-restart-{id}");
        let guard = RemoveContainer { name: name.clone() };
        let output = Command::new("docker")
            .args([
                "run",
                "-d",
                "--pull=never",
                "--restart=always",
                "--memory",
                "64m",
                "--network",
                "none",
                "--label",
                "pasokon.live-test=restarting",
                "--name",
                &name,
                "--entrypoint",
                "/bin/false",
                DESKTOP_IMAGE,
            ])
            .output()
            .expect("run docker cli");
        assert!(
            output.status.success(),
            "docker run failed without pulling: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        for read in 0..10 {
            let memory = env
                .backend
                .memory()
                .await
                .unwrap_or_else(|e| panic!("memory read {read} failed: {}", e.message));
            assert!(memory.is_some());
            tokio::time::sleep(Duration::from_millis(900)).await;
        }
        drop(guard);
    })
    .await;
}
