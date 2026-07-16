# 櫻花演算 · Reaction-Diffusion

> Gray-Scott 反應擴散模擬 — Rust 撰寫、編譯為 WebAssembly 的運算核心，搭配單檔互動網頁，即時對照 WASM 與 JavaScript 引擎的效能差異。

**🌸 線上展示 → https://rushiaismywaifu.github.io/reaction-diffusion-wasm/**

## 這是什麼？

[Gray-Scott 模型](https://en.wikipedia.org/wiki/Reaction%E2%80%93diffusion_system)是經典的反應擴散系統：兩種虛擬化學物質 U、V 在網格上擴散並互相反應，僅憑 feed（$f$）與 kill（$k$）兩個參數，就能長出珊瑚、斑點、迷宮等有機圖樣。

$$\frac{\partial u}{\partial t} = D_u \nabla^2 u - uv^2 + f(1-u)$$

$$\frac{\partial v}{\partial t} = D_v \nabla^2 v + uv^2 - (f+k)\,v$$

本專案把這個模擬寫成 Rust crate 並編譯為 WebAssembly；網頁端另備一份演算法完全相同的純 JavaScript 引擎，可一鍵切換（切換時保留當前畫面狀態），即時比較兩者的 FPS、每幀運算時間與吞吐量（格/秒）。

## 特色

- **雙引擎對照** — WASM 與 JS 引擎逐行等價（同樣的 f32 運算、同樣的色彩映射），效能差異一目了然
- **數值核心** — f32 精度、3×3 九點 Laplacian、雙緩衝 ping-pong 更新、固定邊界（無每步邊緣複製）
- **互動** — 滑鼠／觸控拖曳播撒反應、6 種圖樣預設、128²–512² 解析度、1–20 迭代/幀、櫻／墨／燼三種配色
- **單檔部署** — demo 頁內嵌 base64 預編譯 WASM，用 `file://` 直接開啟即可執行，無需伺服器（僅字型來自 Google Fonts，離線時自動退回系統字型）

## 圖樣預設

| 圖樣 | feed | kill |
|------|--------|--------|
| 珊瑚 | 0.0545 | 0.0620 |
| 分裂 | 0.0367 | 0.0649 |
| 迷宮 | 0.0290 | 0.0570 |
| 斑點 | 0.0250 | 0.0600 |
| 蟲群 | 0.0340 | 0.0630 |
| 流動 | 0.0180 | 0.0510 |

（擴散係數固定為 $D_u = 1.0$、$D_v = 0.5$，$\Delta t = 1.0$）

## 專案結構

```
├── Cargo.toml               # crate 設定（cdylib、release 最佳化）
├── src/lib.rs               # Gray-Scott 核心，純 C ABI 匯出
└── reaction-diffusion.html  # 單檔互動 demo（內嵌預編譯 WASM + JS 對照引擎）
```

## 從原始碼建置 WASM

```bash
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown
# 產出 → target/wasm32-unknown-unknown/release/reaction.wasm
```

頁面內嵌的預編譯模組與本 crate 匯出**完全相同的 ABI**（純 C ABI + `memory`，不使用 wasm-bindgen），因此建置出的 `reaction.wasm` 可直接替換：將檔案轉為 base64 後換掉頁面裡的 `WASM_B64` 字串即可，JS 載入端不需任何修改。

## 匯出 ABI

| 函式 | 說明 |
|------|------|
| `init(w, h)` | 配置緩衝區並播下初始狀態 |
| `reset()` | 重新播種（不重新配置記憶體） |
| `set_params(feed, kill, dA, dB, dt)` | 設定反應／擴散參數 |
| `step(iters)` | 推進模擬 `iters` 步 |
| `seed(cx, cy, r, amount)` | 在圓形範圍內播撒 V（滑鼠繪製用） |
| `render(style)` | 由 V 場寫出 RGBA（0 櫻 / 1 墨 / 2 燼） |
| `rgba_ptr()` | RGBA 輸出緩衝區指標 |
| `u_ptr()` / `v_ptr()` | 目前（front）U／V 場指標 |
| `get_width()` / `get_height()` | 網格尺寸 |

單執行緒設計，所有狀態存於模組內部的靜態緩衝區。

## 部署

`gh-pages` 分支上的 `index.html` 是 `reaction-diffusion.html` 的原樣複本，由 GitHub Pages 自動部署。
