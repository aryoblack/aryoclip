"""Server RVC lokal ringan untuk AryoClip (Edge-TTS -> RVC Voice Conversion).

Cara pakai (di environment Python terpisah yang terpasang rvc-python):
    python -m venv .venv-rvc
    .venv-rvc\\Scripts\\pip install rvc-python fastapi uvicorn python-multipart
    .venv-rvc\\Scripts\\python scripts\\rvc_local_server.py --model path\\ke\\suara.pth --port 5050
"""
from __future__ import annotations

import argparse
import os
import tempfile
from pathlib import Path

from fastapi import FastAPI, File, Form, HTTPException, UploadFile
from fastapi.responses import Response
import uvicorn

app = FastAPI(title="AryoClip Local RVC Server")

_RVC_INSTANCE = None
_LOADED_MODEL = ""
_DEFAULT_MODEL = os.environ.get("RVC_MODEL_PATH", "")
_DEFAULT_INDEX = os.environ.get("RVC_INDEX_PATH", "")
_DEVICE = os.environ.get("RVC_DEVICE", "cpu")


def _get_rvc(model_path: str, index_path: str = ""):
    global _RVC_INSTANCE, _LOADED_MODEL
    try:
        from rvc_python.infer import RVCInference  # type: ignore
    except ImportError as exc:
        raise RuntimeError(
            "Paket 'rvc-python' belum terpasang. Jalankan: pip install rvc-python fastapi uvicorn python-multipart"
        ) from exc

    chosen = (model_path or _DEFAULT_MODEL).strip()
    if not chosen or not Path(chosen).is_file():
        raise FileNotFoundError(f"File model .pth RVC tidak ditemukan: {chosen or '(kosong)'}")

    if _RVC_INSTANCE is None:
        _RVC_INSTANCE = RVCInference(device=_DEVICE)

    if _LOADED_MODEL != chosen:
        _RVC_INSTANCE.load_model(chosen)
        _LOADED_MODEL = chosen
    return _RVC_INSTANCE


@app.get("/health")
def health():
    return {
        "ok": True,
        "device": _DEVICE,
        "default_model": _DEFAULT_MODEL,
        "loaded_model": _LOADED_MODEL,
    }


@app.post("/convert")
async def convert_voice(
    file: UploadFile = File(...),
    model_path: str = Form(""),
    index_path: str = Form(""),
    pitch: int = Form(0),
):
    try:
        rvc = _get_rvc(model_path, index_path)
    except (FileNotFoundError, RuntimeError) as exc:
        raise HTTPException(400, str(exc)) from None

    suffix = Path(file.filename or "input.mp3").suffix.lower() or ".mp3"
    data = await file.read()
    if not data:
        raise HTTPException(400, "File audio input kosong")

    with tempfile.TemporaryDirectory(prefix="aryoclip-rvc-") as td:
        in_path = Path(td) / f"in{suffix}"
        out_path = Path(td) / "out.wav"
        in_path.write_bytes(data)

        rvc.set_params(f0up_key=int(pitch), f0method="rmvpe", index_rate=0.5)
        rvc.infer_file(str(in_path), str(out_path))
        if not out_path.is_file():
            raise HTTPException(500, "RVC gagal menghasilkan file output")
        return Response(content=out_path.read_bytes(), media_type="audio/wav")


def main():
    global _DEFAULT_MODEL, _DEFAULT_INDEX, _DEVICE
    ap = argparse.ArgumentParser(description="AryoClip Local RVC Server")
    ap.add_argument("--model", default=_DEFAULT_MODEL, help="Path ke file model .pth")
    ap.add_argument("--index", default=_DEFAULT_INDEX, help="Path ke file .index (opsional)")
    ap.add_argument("--device", default=_DEVICE, help="cpu atau cuda:0")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=5050)
    args = ap.parse_args()

    _DEFAULT_MODEL = args.model
    _DEFAULT_INDEX = args.index
    _DEVICE = args.device
    uvicorn.run(app, host=args.host, port=args.port)


if __name__ == "__main__":
    main()
