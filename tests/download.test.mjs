import assert from 'node:assert/strict';
import {test} from 'node:test';
import {detectPlatform,validDownloads} from '../website/download.mjs';

test('desktop selection handles both mac architectures, x64 Linux and Windows', () => {
  assert.equal(detectPlatform({platform:'MacIntel',userAgent:'Macintosh; Intel Mac OS X'}),'macos-universal');
  assert.equal(detectPlatform({platform:'Linux x86_64',userAgent:'X11; Linux x86_64'}),'linux-x86_64');
  assert.equal(detectPlatform({platform:'Win32',userAgent:'Windows NT 10.0; Win64; x64'}),'windows-x86_64');
  assert.equal(detectPlatform({userAgentData:{platform:'Linux',architecture:'x86',bitness:'64'}}),'linux-x86_64');
});

test('unknown, mobile and ARM platforms keep explicit download choices', () => {
  for (const nav of [
    {}, {platform:'Linux',userAgent:'Linux aarch64'},
    {platform:'MacIntel',maxTouchPoints:5}, {platform:'Linux',userAgent:'Android'},
    {platform:'Win32',userAgentData:{platform:'Windows',architecture:'arm',bitness:'64'}},
    {platform:'Linux',userAgent:'Linux i686'},
  ]) assert.equal(detectPlatform(nav),null);
});

test('release links require HTTPS, a supported platform, and a checksum', () => {
  const good = {platform:'macos-universal',url:'https://example.com/Batik.dmg',sha256:'a'.repeat(64)};
  assert.deepEqual(validDownloads({downloads:[good,{...good,url:'javascript:alert(1)'},{...good,sha256:''},{...good,platform:'android'}]}),[good]);
  assert.deepEqual(validDownloads(null),[]);
});
