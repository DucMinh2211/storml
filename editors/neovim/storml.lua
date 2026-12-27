-- StorML Neovim integration (supports both `*.storml` and `*.storml.md`)
-- Put this file in `~/.config/nvim/after/plugin/storml.lua` (or `require("storml")` in init.lua).
-- Make sure `storml` is in your PATH (e.g. `cargo install --path crates/storml-cli`).

vim.filetype.add({
  extension = {
    storml = "storml",
  },
  pattern = {
    [".*%.storml%.md"] = "storml",
  },
})

vim.api.nvim_create_autocmd("FileType", {
  pattern = "storml",
  callback = function(args)
    local buf = args.buf
    local root_dir = vim.fs.dirname(
      vim.fs.find({ "storml.toml", ".git" }, { upward = true, path = vim.api.nvim_buf_get_name(buf) })[1]
    ) or vim.fn.getcwd()

    vim.lsp.start({
      name = "storml-lsp",
      cmd = { "storml", "lsp" },
      root_dir = root_dir,
    })
  end,
})
