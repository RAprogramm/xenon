// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The arguments a container starts with: GPUs and publishing.

use crate::{
    config::Config,
    error::{AppError, AppResult}
};

/// GPU device and isolation arguments for engine containers.
#[derive(Debug, Clone, Default)]
pub struct GpuArgs {
    pub devices:        Vec<String>,
    pub group_add:      Vec<String>,
    pub security_opt:   Vec<String>,
    pub ipc:            String,
    pub ulimit_memlock: String
}

impl GpuArgs {
    /// The GPU devices and the isolation the engine needs.
    #[must_use]
    pub fn engine_defaults() -> Self {
        Self {
            devices:        vec!["/dev/kfd".to_string(), "/dev/dri".to_string()],
            group_add:      vec!["keep-groups".to_string()],
            security_opt:   vec!["seccomp=unconfined".to_string()],
            ipc:            "host".to_string(),
            ulimit_memlock: "-1:-1".to_string()
        }
    }

    #[must_use]
    pub fn to_podman_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        for dev in &self.devices {
            args.push("--device".to_string());
            args.push(dev.clone());
        }
        for g in &self.group_add {
            args.push("--group-add".to_string());
            args.push(g.clone());
        }
        for opt in &self.security_opt {
            args.push("--security-opt".to_string());
            args.push(opt.clone());
        }
        args.push("--ipc".to_string());
        args.push(self.ipc.clone());
        args.push("--ulimit".to_string());
        args.push(format!("memlock={}", self.ulimit_memlock));
        args
    }
}

/// Port publishing arguments.
#[derive(Debug, Clone)]
pub struct PublishArgs {
    /// The address the port is published on.
    pub bind_host:      String,
    /// The port on the host.
    pub host_port:      u16,
    /// The port the API listens on inside the container.
    pub container_port: u16
}

/// The names that always mean this machine.
const LOOPBACK_NAMES: [&str; 3] = ["127.0.0.1", "localhost", "::1"];

impl PublishArgs {
    /// Build the publishing arguments from the configuration.
    ///
    /// # Arguments
    ///
    /// * `config` — the loaded configuration.
    ///
    /// # Returns
    ///
    /// The arguments the container publishes its port with.
    ///
    /// # Errors
    ///
    /// Returns an error when the address the configuration names is not on this
    /// machine.
    pub fn from_config(config: &Config) -> AppResult<Self> {
        let bind_host = config.resolved_string("BIND_HOST", "BIND_HOST", "127.0.0.1");
        let host_port = config.server_port();
        if bind_host != "0.0.0.0"
            && !LOOPBACK_NAMES.contains(&bind_host.as_str())
            && !address_belongs_to_machine(&bind_host)?
        {
            return Err(AppError::InvalidArgument {
                details: format!("BIND_HOST '{bind_host}' is not an address on this machine")
            });
        }
        let container_port = config.resolved_value::<u16>(
            "HALOGEN_API_PORT",
            "HALOGEN_API_PORT",
            Config::DEFAULT_PORT
        );
        Ok(Self {
            bind_host,
            host_port,
            container_port
        })
    }

    #[must_use]
    pub fn to_podman_args(&self) -> Vec<String> {
        if self.bind_host == "0.0.0.0" {
            return vec![
                "-p".to_string(),
                format!("{}:{}", self.host_port, self.container_port),
            ];
        }
        vec![
            "-p".to_string(),
            format!(
                "{}:{}:{}",
                publish_address(&self.bind_host),
                self.host_port,
                self.container_port
            ),
        ]
    }
}

/// The address as podman takes it in a published port.
///
/// Podman reads a port only after an address it can parse, so the loopback
/// name becomes its address and an IPv6 address goes in brackets.
///
/// # Arguments
///
/// * `host` — the address or the name the configuration names.
fn publish_address(host: &str) -> String {
    if host == "localhost" {
        return "127.0.0.1".to_string();
    }
    if host.contains(':') && !host.starts_with('[') {
        return format!("[{host}]");
    }
    host.to_string()
}

fn address_belongs_to_machine(ip: &str) -> AppResult<bool> {
    let output = std::process::Command::new("hostname")
        .args(["-I"])
        .output()?;
    let addresses = String::from_utf8_lossy(&output.stdout);
    Ok(addresses.split_whitespace().any(|a| a == ip))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    /// The publishing arguments for one bind address.
    fn publish(bind_host: &str) -> PublishArgs {
        PublishArgs {
            bind_host:      bind_host.to_string(),
            host_port:      8731,
            container_port: 8731
        }
    }

    #[test]
    fn a_loopback_name_publishes_on_this_machine() {
        assert_eq!(
            publish("localhost").to_podman_args(),
            vec!["-p".to_string(), "127.0.0.1:8731:8731".to_string()]
        );
        assert_eq!(
            publish("::1").to_podman_args(),
            vec!["-p".to_string(), "[::1]:8731:8731".to_string()]
        );
        assert_eq!(
            publish("0.0.0.0").to_podman_args(),
            vec!["-p".to_string(), "8731:8731".to_string()]
        );
    }

    #[test]
    fn a_loopback_name_is_an_address_this_machine_has() {
        for name in LOOPBACK_NAMES {
            let config = Config {
                bind_host: Some(name.to_string()),
                ..Config::default()
            };
            assert!(
                PublishArgs::from_config(&config).is_ok(),
                "{name} should name this machine"
            );
        }
    }

    #[test]
    fn test_publish_args_localhost() {
        let config = Config {
            bind_host: Some("127.0.0.1".to_string()),
            port: Some(8731),
            ..Config::default()
        };
        let pub_args = PublishArgs::from_config(&config).unwrap();
        assert_eq!(pub_args.bind_host, "127.0.0.1");
        assert_eq!(pub_args.to_podman_args(), vec!["-p", "127.0.0.1:8731:8731"]);
    }

    #[test]
    fn test_publish_args_all_interfaces() {
        let config = Config {
            bind_host: Some("0.0.0.0".to_string()),
            port: Some(8731),
            ..Config::default()
        };
        let pub_args = PublishArgs::from_config(&config).unwrap();
        assert_eq!(pub_args.to_podman_args(), vec!["-p", "8731:8731"]);
    }

    #[test]
    fn test_gpu_args() {
        let gpu = GpuArgs::engine_defaults();
        let args = gpu.to_podman_args();
        assert!(args.iter().any(|i| i == "--device"));
        assert!(args.iter().any(|i| i == "/dev/kfd"));
        assert!(args.iter().any(|i| i == "/dev/dri"));
        assert!(args.iter().any(|i| i == "--ipc"));
        assert!(args.iter().any(|i| i == "host"));
    }

    #[test]
    fn the_container_port_follows_the_api_port() {
        let config = Config {
            halogen_api_port: Some(9000),
            port: Some(8731),
            ..Config::default()
        };
        let pub_args = PublishArgs::from_config(&config).unwrap();
        assert_eq!(pub_args.host_port, 8731);
        assert_eq!(pub_args.container_port, 9000);
    }

    #[test]
    fn the_container_port_keeps_the_default_when_no_api_port_is_set() {
        let config = Config {
            port: Some(8731),
            ..Config::default()
        };
        let pub_args = PublishArgs::from_config(&config).unwrap();
        assert_eq!(pub_args.container_port, Config::DEFAULT_PORT);
    }
}
