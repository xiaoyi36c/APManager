// 打包 APMI 运行时（Resources\Loader）为 GitHub Release 资产：
//   dist-apmi\APMI-<版本>.zip   压缩包（根目录即 d3d11.dll / d3dx.ini / Core\APMI）
//   dist-apmi\apmi.json         清单（版本 / 下载地址 / sha256 / 大小）
//
// 用法：npm run pack:apmi [版本号]
// 版本号缺省为 1.3.3-APMI；清单里的下载地址取自 src-tauri/src/apmi.rs 的 RELEASE_REPO。

import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { deflateRawSync } from "node:zlib";

const ROOT = path.resolve(fileURLToPath(new URL("..", import.meta.url)));
const SRC = path.join(ROOT, "Resources", "Loader");
const OUT_DIR = path.join(ROOT, "dist-apmi");
const DEFAULT_VERSION = "1.3.3-APMI";

/** 用户数据与日志不进包：安装时这些文件永不覆盖 */
const SKIP_TOP_DIRS = new Set(["mods", "shaderfixes"]);
const SKIP_NAMES = new Set(["d3dx_user.ini", "d3d11_log.txt"]);
const REQUIRED = ["d3d11.dll", "d3dcompiler_47.dll", "d3dx.ini", "Core/APMI/main.ini"];

const CRC_TABLE = (() => {
  const table = new Int32Array(256);
  for (let i = 0; i < 256; i += 1) {
    let c = i;
    for (let k = 0; k < 8; k += 1) {
      c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[i] = c;
  }
  return table;
})();

function crc32(buf) {
  let c = -1;
  for (let i = 0; i < buf.length; i += 1) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ -1) >>> 0;
}

function dosDateTime(date) {
  const time =
    (date.getHours() << 11) | (date.getMinutes() << 5) | Math.floor(date.getSeconds() / 2);
  const day = ((date.getFullYear() - 1980) << 9) | ((date.getMonth() + 1) << 5) | date.getDate();
  return { time: time & 0xffff, date: day & 0xffff };
}

/** 递归收集要打包的文件（相对路径统一用 /） */
function collect(dir, prefix = "", out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
    const abs = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (!prefix && SKIP_TOP_DIRS.has(entry.name.toLowerCase())) {
        continue;
      }
      collect(abs, rel, out);
      continue;
    }
    if (prefix === "" && SKIP_NAMES.has(entry.name.toLowerCase())) {
      continue;
    }
    if (/\.(log|zip)$/i.test(entry.name)) {
      continue;
    }
    out.push({ rel, abs });
  }
  return out;
}

/** 只依赖 node:zlib 的最小 zip 写入（deflate，无 zip64） */
function buildZip(files) {
  const localParts = [];
  const centralParts = [];
  let offset = 0;
  let count = 0;

  for (const file of files) {
    const raw = fs.readFileSync(file.abs);
    const packed = deflateRawSync(raw, { level: 9 });
    const name = Buffer.from(file.rel, "utf8");
    const crc = crc32(raw);
    const stamp = dosDateTime(fs.statSync(file.abs).mtime);

    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0x0800, 6); // UTF-8 文件名
    local.writeUInt16LE(8, 8); // deflate
    local.writeUInt16LE(stamp.time, 10);
    local.writeUInt16LE(stamp.date, 12);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(packed.length, 18);
    local.writeUInt32LE(raw.length, 22);
    local.writeUInt16LE(name.length, 26);
    local.writeUInt16LE(0, 28);
    localParts.push(local, name, packed);

    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(0x0800, 8);
    central.writeUInt16LE(8, 10);
    central.writeUInt16LE(stamp.time, 12);
    central.writeUInt16LE(stamp.date, 14);
    central.writeUInt32LE(crc, 16);
    central.writeUInt32LE(packed.length, 20);
    central.writeUInt32LE(raw.length, 24);
    central.writeUInt16LE(name.length, 28);
    central.writeUInt16LE(0, 30);
    central.writeUInt16LE(0, 32);
    central.writeUInt16LE(0, 34);
    central.writeUInt16LE(0, 36);
    central.writeUInt32LE(0, 38);
    central.writeUInt32LE(offset, 42);
    centralParts.push(central, name);

    offset += local.length + name.length + packed.length;
    count += 1;
  }

  const centralSize = centralParts.reduce((sum, part) => sum + part.length, 0);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(0, 4);
  end.writeUInt16LE(0, 6);
  end.writeUInt16LE(count, 8);
  end.writeUInt16LE(count, 10);
  end.writeUInt32LE(centralSize, 12);
  end.writeUInt32LE(offset, 16);
  end.writeUInt16LE(0, 20);

  return Buffer.concat([...localParts, ...centralParts, end]);
}

function releaseBase() {
  // 运行时与 APManager 是两个项目：仓库地址以 apmi.rs 的 RELEASE_REPO 为准
  const source = fs.readFileSync(path.join(ROOT, "src-tauri", "src", "apmi.rs"), "utf8");
  const match = source.match(/RELEASE_REPO:\s*&str\s*=\s*"([^"]+)"/);
  const repo = match ? match[1] : "xiaoyi36c/APMI";
  return `https://github.com/${repo}`;
}

function main() {
  const version = (process.argv[2] || DEFAULT_VERSION).trim();
  if (!fs.existsSync(SRC)) {
    console.error(`缺少运行时目录: ${SRC}`);
    process.exit(1);
  }

  const files = collect(SRC).sort((a, b) => a.rel.localeCompare(b.rel));
  const present = new Set(files.map((file) => file.rel));
  const missing = REQUIRED.filter((rel) => !present.has(rel));
  if (missing.length > 0) {
    console.error(`运行时目录缺少必要文件: ${missing.join("、")}`);
    process.exit(1);
  }

  fs.mkdirSync(OUT_DIR, { recursive: true });
  const zipName = `APMI-${version}.zip`;
  const zipPath = path.join(OUT_DIR, zipName);
  const buffer = buildZip(files);
  fs.writeFileSync(zipPath, buffer);

  const sha256 = createHash("sha256").update(buffer).digest("hex");
  const manifest = {
    version,
    url: `${releaseBase()}/releases/latest/download/${zipName}`,
    sha256,
    size: buffer.length,
    notes: "",
  };
  fs.writeFileSync(path.join(OUT_DIR, "apmi.json"), `${JSON.stringify(manifest, null, 2)}\n`);

  console.log(`已打包 ${files.length} 个文件 → ${path.relative(ROOT, zipPath)}`);
  console.log(`  ${(buffer.length / 1024 / 1024).toFixed(2)} MB · sha256 ${sha256}`);
  console.log(`清单 → ${path.relative(ROOT, path.join(OUT_DIR, "apmi.json"))}`);
  console.log("把这两个文件上传到 GitHub Release（tag 任意，需设为 latest）即可。");
}

main();
