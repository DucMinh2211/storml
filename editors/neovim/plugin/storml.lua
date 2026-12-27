if vim.g.loaded_storml then
  return
end
vim.g.loaded_storml = true

vim.api.nvim_create_autocmd("FileType", {
  pattern = "storml",
  callback = function(args)
    local root_dir = vim.fs.dirname(
      vim.fs.find({ "storml.toml", ".git" }, { upward = true, path = vim.api.nvim_buf_get_name(args.buf) })[1]
    ) or vim.fn.getcwd()

    vim.lsp.start({
      name = "storml-lsp",
      cmd = vim.g.storml_cmd or { "storml", "lsp" },
      init_options = vim.g.storml_lang and { locale = vim.g.storml_lang } or nil,
      root_dir = root_dir,
    })
  end,
})
