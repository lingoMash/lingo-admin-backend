//! 生成 SM2 密钥对：私钥注入后端环境变量，公钥写入前端构建环境变量。
//!
//! 用法：`cargo run --bin sm2-keygen`

// MSVC 链接器会向 stdout 输出创建 .lib/.exp 的正常信息，不属代码告警。
#![allow(linker_messages)]

use sm2::{SecretKey, elliptic_curve::Generate};

fn main() {
    let secret = SecretKey::generate();
    let private_key = hex::encode(secret.to_bytes());
    let public_key = hex::encode(secret.public_key().to_sec1_bytes());

    println!("# 后端环境变量（写入本仓根目录 .env）");
    println!("SM2_PRIVATE_KEY={private_key}");
    println!("# 前端构建环境变量（写入 lingo-admin-pc 仓根目录 .env）");
    println!("VITE_CRYPTO_PUBLIC_KEY={public_key}");
}
