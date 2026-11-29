local host, file, text, clean = ...
local api = vim.api
local buffer = api.nvim_get_current_buf()
vim.g.batik_document = buffer
if vim.fn.exists('+winfixbuf') == 1 then vim.wo.winfixbuf = true end
local dos = text:find('\r\n', 1, true) and not text:gsub('\r\n', ''):find('\n', 1, true)
local sep = dos and '\r\n' or '\n'
local lines = vim.split(text, sep, {plain = true})
local eol = text:sub(-1) == '\n'
if eol then table.remove(lines) end
api.nvim_buf_set_name(buffer, file)
vim.bo[buffer].buftype = 'acwrite'
vim.bo[buffer].bufhidden = 'hide'
vim.bo[buffer].swapfile = false
api.nvim_buf_set_lines(buffer, 0, -1, false, lines)
vim.bo[buffer].fileformat = dos and 'dos' or 'unix'
vim.bo[buffer].endofline = eol
vim.bo[buffer].fixendofline = false
vim.bo[buffer].filetype = vim.filetype.match({filename = file}) or ''
vim.bo[buffer].modified = false
if clean then
    vim.opt.number = true
    vim.opt.mouse = 'a'
    vim.opt.laststatus = 0
    vim.opt.showtabline = 0
    vim.opt.signcolumn = 'no'
    vim.opt.fillchars = {eob = ' '}
    vim.opt.termguicolors = true
    api.nvim_set_hl(0, 'Normal', {fg = '#e2e5df', bg = '#191c1e'})
    api.nvim_set_hl(0, 'LineNr', {fg = '#79847f'})
    api.nvim_set_hl(0, 'Visual', {bg = '#3d5350'})
end
api.nvim_create_autocmd('BufModifiedSet', {buffer = buffer, callback = function()
    vim.rpcnotify(host, 'batik_dirty', vim.bo[buffer].modified)
end})
api.nvim_create_autocmd('BufWriteCmd', {buffer = buffer, callback = function()
    local ending = vim.bo[buffer].fileformat == 'dos' and '\r\n' or '\n'
    local content = table.concat(api.nvim_buf_get_lines(buffer, 0, -1, false), ending)
    if vim.bo[buffer].endofline then content = content .. ending end
    local err = vim.rpcrequest(host, 'batik_write', content)
    if type(err) == 'string' then error(err, 0) end
    vim.bo[buffer].modified = false
    vim.rpcnotify(host, 'batik_dirty', false)
end})
vim.rpcnotify(host, 'batik_ready')
