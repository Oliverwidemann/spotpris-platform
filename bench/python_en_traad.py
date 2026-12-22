"""Kun til benchmarken: Python-serveren med én arbejdstråd i stedet for FastAPI's 40.

`/predict` holder GIL'en det meste af tiden, så flere tråde giver ikke mere gennemløb på én
CPU, kun kamp om den. Varianten viser, hvad Python kan, når det er stillet ind til formålet.
"""

import anyio
import uvicorn

from spotpris_serving.app import create_app


async def main() -> None:
    anyio.to_thread.current_default_thread_limiter().total_tokens = 1
    config = uvicorn.Config(create_app(), host="0.0.0.0", port=8000, access_log=False)
    await uvicorn.Server(config).serve()


anyio.run(main)
