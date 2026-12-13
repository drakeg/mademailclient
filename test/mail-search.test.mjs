import test from 'node:test';
import assert from 'node:assert/strict';
import {compileMailSearch} from '../packages/core/mail-search.mjs';
const m={from:'Alice Smith',email:'alice@example.com',to:'Bob',subject:'December invoice',body:'Payment due',unread:true,hasAttachment:true};
test('structured search combines fields and quoted phrases',()=>{
 assert.ok(compileMailSearch('from:alice subject:"December invoice" has:attachment is:unread')(m));
 assert.ok(!compileMailSearch('from:bob')(m));
 assert.ok(!compileMailSearch('is:read')(m));
});
test('negation, plain words and missing fields',()=>{
 assert.ok(compileMailSearch('payment -is:flagged')(m));
 assert.ok(!compileMailSearch('-has:attachment')(m));
 assert.ok(compileMailSearch('')({}));
 assert.ok(!compileMailSearch('from:alice')({}));
 assert.ok(compileMailSearch('https://example.com')({body:'https://example.com'}));
});
