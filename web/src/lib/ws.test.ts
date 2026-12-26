import { describe, expect, it } from 'vitest';
import {
  decodeBinaryServerFrame,
  encodeImportBundleFrame,
  encodePutAssetFrame,
} from './ws';

describe('ws binary codec', () => {
  it('decodes artwork binary frame', () => {
    const entity = new TextEncoder().encode('media_player.living');
    const rgba = new Uint8Array([255, 0, 128, 255]);
    const buf = new ArrayBuffer(15 + entity.length + rgba.length);
    const view = new DataView(buf);
    const u8 = new Uint8Array(buf);
    u8[0] = 1;
    view.setBigUint64(1, 0x1122334455667788n, false);
    view.setUint16(9, 1, false);
    view.setUint16(11, 1, false);
    view.setUint16(13, entity.length, false);
    u8.set(entity, 15);
    u8.set(rgba, 15 + entity.length);

    const frame = decodeBinaryServerFrame(buf);
    expect(frame?.kind).toBe('artwork');
    if (frame?.kind === 'artwork') {
      expect(frame.entity).toBe('media_player.living');
      expect(frame.key).toBe(0x1122334455667788n);
      expect(frame.width).toBe(1);
      expect(frame.height).toBe(1);
      expect(Array.from(frame.rgba)).toEqual([255, 0, 128, 255]);
    }
  });

  it('encodes put_asset and import_bundle uploads', () => {
    const put = encodePutAssetFrame(42, 'plan.png', new Uint8Array([1, 2, 3]));
    const view = new DataView(put.buffer);
    expect(put[0]).toBe(1);
    expect(view.getUint32(1, false)).toBe(42);
    expect(view.getUint16(5, false)).toBe(8);
    expect(Array.from(put.subarray(15))).toEqual([1, 2, 3]);

    const imp = encodeImportBundleFrame(new Uint8Array([9, 8]), true, true);
    expect(Array.from(imp)).toEqual([2, 3, 9, 8]);
  });
});
