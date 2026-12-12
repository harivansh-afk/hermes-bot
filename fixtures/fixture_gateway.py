import asyncio
from contextlib import asynccontextmanager

import websockets
from websockets.exceptions import ConnectionClosedError
from websockets.frames import Close


@asynccontextmanager
async def ready_gateway(url, timeout):
    starting = Close(4513, "gateway_unavailable: gateway_starting:deadline")
    async with asyncio.timeout(timeout) as deadline:
        while True:
            async with websockets.connect(url, origin=None) as socket:
                try:
                    ready = await socket.recv()
                except ConnectionClosedError as exc:
                    if exc.rcvd != starting:
                        raise
                    continue
                deadline.reschedule(None)
                yield socket, ready
                return
