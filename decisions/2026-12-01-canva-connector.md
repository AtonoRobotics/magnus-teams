# Canva connector (`catalog/canva.toml`)

## Choice
Added Canva as a remote catalog connector (`category = "design"`, `endpoint = "https://mcp.canva.com/mcp"`, `registration = "dcr"`) classifying Canva's official MCP tools across design discovery, AI generation, transactional editing, exports, assets, folders, brand templates/autofill, and comments, with `reach = "self"` on non-shared/uncommitted writes and a 15-minute `[[watch]]` on `search-designs`.

## Reason
Canva hosts an official per-user OAuth 2.1 MCP server with Dynamic Client Registration, requiring no preregistered client secret while exposing design generation, editing transactions, brand template autofill, and exports that go beyond the raw Connect REST API.
