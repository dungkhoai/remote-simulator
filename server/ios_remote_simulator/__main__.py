"""ios-remote-simulator        chạy server cho app iPhone
ios-remote-simulator mcp    MCP server (stdio) cho agent đọc bug
"""
import sys


def main():
    if sys.argv[1:2] == ["mcp"]:
        del sys.argv[1]
        from . import mcp_server
        return mcp_server.main()
    import asyncio

    from . import host
    asyncio.run(host.main())


if __name__ == "__main__":
    main()
