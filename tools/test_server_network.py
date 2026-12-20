"""Check the network fixture against a local echo server without Docker."""
import asyncio
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from native_pg_network import prepare_windows_cluster
from server_network import Link


class ClusterTests(unittest.TestCase):
    def test_grant_only_to_runner_and_only_on_new_database(self):
        with tempfile.TemporaryDirectory() as tmp, \
                patch('native_pg_network.subprocess.check_output',
                      return_value=b'"runner","S-1-5-21-42-1001"\r\n'), \
                patch('native_pg_network.subprocess.run') as grant:
            data = Path(tmp) / 'cluster'
            prepare_windows_cluster(data)
            self.assertEqual(grant.call_args.args[0],
                             ['icacls.exe', data, '/inheritance:r', '/grant:r',
                              '*S-1-5-21-42-1001:(OI)(CI)M'])
            with self.assertRaises(FileExistsError):
                prepare_windows_cluster(data)
            grant.assert_called_once()


class LinkTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        async def echo(reader, writer):
            try:
                while data := await reader.read(8192):
                    writer.write(data)
                    await writer.drain()
            except OSError:
                pass
            finally:
                writer.close()

        async def listen(accept):
            server = await asyncio.start_server(accept, '127.0.0.1', 0)
            self.addAsyncCleanup(server.wait_closed)
            self.addCleanup(server.close)
            return server.sockets[0].getsockname()[1]

        self.link = Link(await listen(echo))
        self.port = await listen(self.link.accept)

    async def asyncTearDown(self):
        self.link.disconnect()
        if self.link.tasks:
            await asyncio.wait_for(asyncio.gather(*self.link.tasks), 2)
        self.assertFalse(self.link.sockets)

    async def connect(self):
        reader, writer = await asyncio.open_connection('127.0.0.1', self.port)
        self.addCleanup(writer.close)
        return reader, writer

    async def test_delay_and_weak_link_preserve_byte_order(self):
        reader, writer = await self.connect()
        data = bytes(range(256)) * 607
        for mode in ['delay', 'weak']:
            self.link.mode = mode
            start = asyncio.get_running_loop().time()
            writer.write(data)
            await writer.drain()
            result = await asyncio.wait_for(reader.readexactly(len(data)), 4)
            self.assertTrue(result == data)
            self.assertGreaterEqual(asyncio.get_running_loop().time() - start, .035)
            self.assertEqual(self.link.counts[mode][2:], [len(data)] * 2)

    async def test_stall_disconnect_and_reconnect(self):
        self.link.mode = 'stall'
        reader, writer = await self.connect()
        writer.write(b'x')
        with self.assertRaises(asyncio.TimeoutError):
            await asyncio.wait_for(reader.read(1), .1)
        self.assertEqual(self.link.counts['stall'], [1, 0, 1, 0])
        self.link.disconnect()
        try:
            self.assertEqual(await asyncio.wait_for(reader.read(1), 1), b'')
        except ConnectionResetError:
            pass
        self.link.mode = 'restore'
        reader, writer = await self.connect()
        writer.write(b'y')
        self.assertEqual(await asyncio.wait_for(reader.read(1), 1), b'y')
        self.assertEqual(self.link.connections, 2)
