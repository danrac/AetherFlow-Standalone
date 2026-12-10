#!/usr/bin/env python3
"""Persistent external workers for deterministic AetherFlow generators."""
import json
import math
import struct
import sys
from fractions import Fraction

PROTOCOL = "aetherflow.effect-worker.persistent.v1"
MASK64 = (1 << 64) - 1
MAX_PIXELS = 4 * 1024 * 1024
MAX_SPRITE_PIXELS = 1024 * 1024
MAX_BIRTHS = 100_000
MAX_ORDINAL = (1 << 32) - 1
MAX_RASTER_PIXEL_VISITS = 50_000_000


def read_exact(stream, size):
    data = bytearray()
    while len(data) < size:
        block = stream.read(size - len(data))
        if not block:
            if not data:
                return None
            raise EOFError("truncated worker packet")
        data.extend(block)
    return bytes(data)


def send(header, pixels=b""):
    payload = json.dumps(header, separators=(",", ":")).encode("utf-8")
    out = sys.stdout.buffer
    out.write(struct.pack("<I", len(payload)))
    out.write(payload)
    out.write(pixels)
    out.flush()


def hash_value(x, y, seed):
    n = (((x & MASK64) * 0x9e3779b97f4a7c15) & MASK64) ^ (((y & MASK64) * 0xbf58476d1ce4e5b9) & MASK64) ^ (seed & MASK64)
    n = ((n ^ (n >> 30)) * 0xbf58476d1ce4e5b9) & MASK64
    n = ((n ^ (n >> 27)) * 0x94d049bb133111eb) & MASK64
    return float((n ^ (n >> 31)) >> 11) / float(1 << 53)


def mix64(value):
    value &= MASK64
    value = ((value ^ (value >> 30)) * 0xbf58476d1ce4e5b9) & MASK64
    value = ((value ^ (value >> 27)) * 0x94d049bb133111eb) & MASK64
    return value ^ (value >> 31)


def particle_unit(seed, event_kind, event_id, ordinal, channel):
    state = mix64(seed ^ 0xa0761d6478bd642f)
    state = mix64(state ^ 0)  # emitter id
    state = mix64(state ^ event_id)
    state = mix64(state ^ ((ordinal << 8) & MASK64) ^ event_kind)
    state = mix64(state ^ channel)
    return float(state >> 11) / float(1 << 53)


def sample_sprite(sprite, u, v):
    pixels, width, height = sprite
    x = min(max(u * width - 0.5, 0.0), width - 1.0)
    y = min(max(v * height - 0.5, 0.0), height - 1.0)
    x0, y0 = math.floor(x), math.floor(y)
    x1, y1 = min(x0 + 1, width - 1), min(y0 + 1, height - 1)
    tx, ty = x - x0, y - y0
    p00, p10 = pixels[y0 * width + x0], pixels[y0 * width + x1]
    p01, p11 = pixels[y1 * width + x0], pixels[y1 * width + x1]
    return tuple(
        ((p00[c] * (1 - tx) + p10[c] * tx) * (1 - ty)
         + (p01[c] * (1 - tx) + p11[c] * tx) * ty)
        for c in range(4)
    )


def system_particles(request, params, width, height, baked_positions=None, sprite=None, sprite_indices=None, appearance=None):
    now = Fraction(int(request["timeNum"]), int(request["timeDen"]))
    seed_value = float(params["seed"])
    if not math.isfinite(seed_value) or seed_value < 0 or seed_value > 65535 or seed_value != round(seed_value):
        raise ValueError("invalid particle seed")
    seed = int(seed_value)
    shape = int(params["emitter_shape"])
    emission = int(params["emission_mode"])
    if shape not in (0, 1, 2, 3) or emission not in (0, 1):
        raise ValueError("unknown particle enum")
    if shape in (2, 3) and baked_positions is None:
        raise ValueError("Bound emitter requires host-resolved positions")
    ox, oy = float(params["emitter_x"]), float(params["emitter_y"])
    cx, cy = width * 0.5 + ox, height * 0.5 + oy
    if shape == 1:
        box_width, box_height = float(params["emitter_width"]), float(params["emitter_height"])
        if not math.isfinite(box_width) or not math.isfinite(box_height) or min(box_width, box_height) < 0:
            raise ValueError("invalid emitter box")
    lifetime = Fraction(round(float(params["lifetime"]) * 1_000_000), 1_000_000)
    if lifetime <= 0:
        raise ValueError("invalid particle lifetime")
    vx, vy = float(params["velocity_x"]), float(params["velocity_y"])
    if not all(math.isfinite(v) and abs(v) <= 1_000_000_000 for v in (cx, cy, vx, vy)):
        raise ValueError("invalid particle motion")
    radius = float(params["sprite_size"])
    if not math.isfinite(radius) or not 0.25 <= radius <= 100:
        raise ValueError("invalid particle radius")
    births = []
    if baked_positions is None:
        if emission == 0:
            rate = float(params["rate"])
            if not math.isfinite(rate) or not 0.001 <= rate <= 1000:
                raise ValueError("invalid particle rate")
            rate_numerator = round(rate * 1000)
            start = Fraction(round(float(params["start_time"]) * 1_000_000), 1_000_000)
            end = Fraction(round(float(params["end_time"]) * 1_000_000), 1_000_000)
            if start < 0 or end <= start:
                raise ValueError("invalid continuous-emission range")
            total = ((end - start) * rate_numerator / 1000)
            total_count = (total.numerator + total.denominator - 1) // total.denominator
            if now < start:
                continuous_count = 0
            else:
                elapsed = min(now, end) - start
                count_value = elapsed * rate_numerator / 1000
                continuous_count = min(total_count, count_value.numerator // count_value.denominator + 1)
            cutoff = now - lifetime
            if cutoff < start:
                first_live = 0
            elif cutoff >= end:
                first_live = total_count
            else:
                elapsed = cutoff - start
                first_live = (elapsed * rate_numerator / 1000).__floor__() + 1
                first_live = min(first_live, total_count)
            if continuous_count > MAX_ORDINAL + 1:
                raise ValueError("particle ordinal exceeds protocol capacity")
            if continuous_count - first_live > MAX_BIRTHS:
                raise ValueError("particle live-query budget exceeded")
            for ordinal in range(first_live, continuous_count):
                birth = start + Fraction(ordinal * 1000, rate_numerator)
                births.append((0, 1, ordinal, birth))
        else:
            count_value = float(params["burst_count"])
            burst_time = Fraction(round(float(params["burst_time"]) * 1_000_000), 1_000_000)
            if not math.isfinite(count_value) or count_value < 0 or count_value > MAX_BIRTHS or count_value != round(count_value) or burst_time < 0:
                raise ValueError("invalid burst")
            if now >= burst_time and now - burst_time < lifetime:
                if int(count_value) + len(births) > MAX_BIRTHS:
                    raise ValueError("particle live-query budget exceeded")
                births.extend((1, 1, ordinal, burst_time) for ordinal in range(int(count_value)))
    positions = []
    if baked_positions is not None:
        if len(baked_positions) > MAX_BIRTHS:
            raise ValueError("baked particle count exceeds worker limits")
        positions = baked_positions
    else:
        for event_kind, event_id, ordinal, birth in births:
            age = now - birth
            if age < 0 or age >= lifetime:
                continue
            age_seconds = float(age)
            if shape == 0:
                px, py = cx, cy
            else:
                px = cx - box_width * 0.5 + box_width * particle_unit(seed, event_kind, event_id, ordinal, 0x706f736974696f6e)
                py = cy - box_height * 0.5 + box_height * particle_unit(seed, event_kind, event_id, ordinal, 0x706f736974696f6f)
            px += vx * age_seconds
            py += vy * age_seconds
            positions.append((px, py))

    radius_x, radius_y = radius, radius
    if sprite is not None:
        longest = max(sprite[1], sprite[2])
        radius_x = radius * sprite[1] / longest
        radius_y = radius * sprite[2] / longest
    raster = []
    raster_visits = 0
    for particle_index, (px, py) in enumerate(positions):
        particle_sprite = sprite
        if sprite_indices is not None:
            particle_sprite = sprite_indices[particle_index]
        values = (1.0, 0.0, 1.0, 1.0, 1.0, 1.0) if appearance is None else appearance[particle_index]
        size, rotation, red, green, blue = values[:5]
        opacity = values[5] if len(values) == 6 else 1.0
        particle_rx, particle_ry = radius_x * size, radius_y * size
        if size == 0.0 or opacity == 0.0:
            raster.append((px, py, 0, 0, 0, 0, particle_rx, particle_ry, size, rotation, red, green, blue, opacity))
            continue
        if appearance is None or particle_sprite is None:
            half_width, half_height = particle_rx, particle_ry
        else:
            radians = math.radians(rotation)
            sin_angle, cos_angle = math.sin(radians), math.cos(radians)
            half_width = abs(cos_angle) * particle_rx + abs(sin_angle) * particle_ry
            half_height = abs(sin_angle) * particle_rx + abs(cos_angle) * particle_ry
        x0, y0 = max(0, math.floor(px - half_width - 0.5)), max(0, math.floor(py - half_height - 0.5))
        x1, y1 = min(width, math.ceil(px + half_width + 0.5)), min(height, math.ceil(py + half_height + 0.5))
        visits = max(0, x1 - x0) * max(0, y1 - y0)
        raster_visits += visits
        if raster_visits > MAX_RASTER_PIXEL_VISITS:
            raise ValueError("particle raster-work budget exceeded")
        raster.append((px, py, x0, y0, x1, y1, particle_rx, particle_ry, size, rotation, red, green, blue, opacity))
    output = bytearray(width * height * 16)
    for particle_index, (px, py, x0, y0, x1, y1, particle_rx, particle_ry, size, rotation, red, green, blue, opacity) in enumerate(raster):
        particle_sprite = sprite
        if sprite_indices is not None:
            particle_sprite = sprite_indices[particle_index]
        for y in range(y0, y1):
            for x in range(x0, x1):
                if sprite is not None:
                    if appearance is None or (size == 1.0 and rotation == 0.0):
                        u = (x + 0.5 - (px - radius_x)) / (2 * radius_x)
                        v = (y + 0.5 - (py - radius_y)) / (2 * radius_y)
                    else:
                        radians = math.radians(rotation)
                        sin_angle, cos_angle = math.sin(radians), math.cos(radians)
                        dx, dy = x + 0.5 - px, y + 0.5 - py
                        local_x, local_y = cos_angle * dx + sin_angle * dy, -sin_angle * dx + cos_angle * dy
                        u = (local_x + particle_rx) / (2 * particle_rx)
                        v = (local_y + particle_ry) / (2 * particle_ry)
                    generated = sample_sprite(particle_sprite, u, v) if 0.0 <= u <= 1.0 and 0.0 <= v <= 1.0 else (0.0, 0.0, 0.0, 0.0)
                else:
                    alpha = max(0.0, min(1.0, particle_rx + 0.5 - math.hypot(x + 0.5 - px, y + 0.5 - py)))
                    generated = (alpha, alpha, alpha, alpha)
                if appearance is not None:
                    generated = (generated[0] * red * opacity, generated[1] * green * opacity,
                                 generated[2] * blue * opacity, generated[3] * opacity)
                if generated[3] <= 0:
                    continue
                offset = (y * width + x) * 16
                previous_alpha = struct.unpack_from("<f", output, offset + 12)[0]
                inverse = 1.0 - generated[3]
                for channel in range(3):
                    previous = struct.unpack_from("<f", output, offset + channel * 4)[0]
                    struct.pack_into("<f", output, offset + channel * 4, generated[channel] + previous * inverse)
                struct.pack_into("<f", output, offset + 12, generated[3] + previous_alpha * inverse)
    return output


def voronoi(x, y, scale, phase, seed):
    nx, ny = x / scale + phase, y / scale
    ix, iy = math.floor(nx), math.floor(ny)
    distance = math.inf
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            cell_x, cell_y = ix + dx, iy + dy
            px = cell_x + hash_value(cell_x, cell_y, seed)
            py = cell_y + hash_value(cell_x, cell_y, seed + 19)
            distance = min(distance, math.hypot(nx - px, ny - py))
    return min(distance, 1.0)


def process_one(mode):
    length = read_exact(sys.stdin.buffer, 4)
    if length is None:
        return False
    header_size = struct.unpack("<I", length)[0]
    if not 1 <= header_size <= 1024 * 1024:
        raise ValueError("invalid request header")
    request = json.loads(read_exact(sys.stdin.buffer, header_size))
    if request.get("protocol") != PROTOCOL:
        raise ValueError("unsupported worker protocol")
    width, height = int(request["width"]), int(request["height"])
    count = width * height
    if width <= 0 or height <= 0 or count > MAX_PIXELS:
        raise ValueError("image dimensions exceed worker limits")
    raw = read_exact(sys.stdin.buffer, count * 16)
    if raw is None:
        raise EOFError("missing image pixels")
    packed = struct.unpack("<" + "f" * count * 4, raw)
    source = [packed[index * 4 : index * 4 + 4] for index in range(count)]
    baked_count = request.get("bakedParticleCount")
    baked_positions = None
    if baked_count is not None:
        baked_count = int(baked_count)
        if baked_count < 0 or baked_count > MAX_BIRTHS:
            raise ValueError("baked particle count exceeds worker limits")
        packed_positions = read_exact(sys.stdin.buffer, baked_count * 16)
        if packed_positions is None:
            raise EOFError("missing baked particle positions")
        values = struct.unpack("<" + "d" * baked_count * 2, packed_positions)
        if any(not math.isfinite(value) or abs(value) > 1_000_000_000 for value in values):
            raise ValueError("invalid baked particle position")
        baked_positions = list(zip(values[::2], values[1::2]))
    sprite_header = request.get("particleSprite")
    sprite = None
    sprite_indices = None
    if sprite_header is not None:
        sprite_width = int(sprite_header["width"])
        sprite_height = int(sprite_header["height"])
        sprite_count = sprite_width * sprite_height
        if (mode != "particles" or sprite_width <= 0 or sprite_height <= 0
                or not 1 <= sprite_count <= MAX_SPRITE_PIXELS or sprite_count != int(sprite_header["pixelCount"])):
            raise ValueError("particle sprite dimensions exceed worker limits")
        sprite_raw = read_exact(sys.stdin.buffer, sprite_count * 16)
        if sprite_raw is None:
            raise EOFError("missing particle sprite pixels")
        sprite_values = struct.unpack("<" + "f" * sprite_count * 4, sprite_raw)
        sprite_pixels = [sprite_values[index * 4:index * 4 + 4] for index in range(sprite_count)]
        if any(not math.isfinite(channel) for pixel in sprite_pixels for channel in pixel) or any(not 0 <= pixel[3] <= 1 for pixel in sprite_pixels):
            raise ValueError("invalid particle sprite pixel")
        sprite = (sprite_pixels, sprite_width, sprite_height)
    atlas_header = request.get("particleSpriteAtlas")
    if atlas_header is not None:
        atlas_width = int(atlas_header["width"])
        atlas_height = int(atlas_header["height"])
        frame_count = int(atlas_header["frameCount"])
        total_pixel_count = atlas_width * atlas_height * frame_count
        index_count = int(atlas_header["particleIndexCount"])
        if (mode != "particles" or sprite is not None or baked_positions is None
                or (frame_count == 0 and (atlas_width != 0 or atlas_height != 0 or total_pixel_count != 0 or index_count != 0))
                or (frame_count > 0 and (atlas_width <= 0 or atlas_height <= 0 or not 1 <= frame_count <= 64))
                or total_pixel_count != int(atlas_header["totalPixelCount"])
                or total_pixel_count > MAX_SPRITE_PIXELS
                or index_count != baked_count or index_count != len(baked_positions)):
            raise ValueError("particle sprite atlas dimensions exceed worker limits")
        atlas_raw = read_exact(sys.stdin.buffer, total_pixel_count * 16) if total_pixel_count else b""
        if atlas_raw is None:
            raise EOFError("missing particle sprite atlas pixels")
        atlas_values = struct.unpack("<" + "f" * total_pixel_count * 4, atlas_raw) if total_pixel_count else ()
        frame_pixel_count = atlas_width * atlas_height
        atlas_frames = []
        for frame_index in range(frame_count):
            start = frame_index * frame_pixel_count * 4
            values = atlas_values[start:start + frame_pixel_count * 4]
            pixels = [values[index * 4:index * 4 + 4] for index in range(frame_pixel_count)]
            if any(not math.isfinite(channel) for pixel in pixels for channel in pixel) or any(not 0 <= pixel[3] <= 1 for pixel in pixels):
                raise ValueError("invalid particle sprite atlas pixel")
            atlas_frames.append((pixels, atlas_width, atlas_height))
        index_raw = read_exact(sys.stdin.buffer, index_count * 4) if index_count else b""
        if index_raw is None:
            raise EOFError("missing particle sprite atlas indices")
        indices = struct.unpack("<" + "I" * index_count, index_raw) if index_count else ()
        if any(index >= frame_count for index in indices):
            raise ValueError("invalid particle sprite atlas index")
        if atlas_frames:
            sprite = atlas_frames[0]
            sprite_indices = [atlas_frames[index] for index in indices]
        else:
            sprite_indices = []
    appearance_count = request.get("particleAppearanceCount")
    over_life_count = request.get("particleOverLifeAppearanceCount")
    over_life_version = request.get("particleOverLifeAppearanceVersion")
    appearance = None
    if over_life_count is None and over_life_version is not None:
        raise ValueError("over-life appearance version requires a payload")
    if appearance_count is not None and over_life_count is not None:
        raise ValueError("static and over-life appearance payloads cannot be combined")
    if appearance_count is not None:
        if type(appearance_count) is not int:
            raise ValueError("particle appearance count must be an integer")
        if (mode != "particles" or baked_positions is None
                or appearance_count != baked_count or appearance_count != len(baked_positions)
                or appearance_count > MAX_BIRTHS):
            raise ValueError("particle appearance count does not match positions")
        appearance_raw = read_exact(sys.stdin.buffer, appearance_count * 20) if appearance_count else b""
        if appearance_raw is None:
            raise EOFError("missing particle appearance values")
        values = struct.unpack("<" + "f" * appearance_count * 5, appearance_raw) if appearance_count else ()
        appearance = [values[index * 5:index * 5 + 5] for index in range(appearance_count)]
        if any(not all(math.isfinite(value) for value in sample)
               or not 0 <= sample[0] <= 4 or not -360 <= sample[1] <= 360
               or any(not 0 <= value <= 4 for value in sample[2:])
               for sample in appearance):
            raise ValueError("invalid particle appearance values")
    if over_life_count is not None:
        if over_life_version != 1:
            raise ValueError("unsupported particle over-life appearance version")
        if type(over_life_count) is not int:
            raise ValueError("particle over-life count must be an integer")
        if (mode != "particles" or baked_positions is None
                or over_life_count != baked_count or over_life_count != len(baked_positions)
                or over_life_count > MAX_BIRTHS):
            raise ValueError("particle over-life count does not match positions")
        over_life_raw = read_exact(sys.stdin.buffer, over_life_count * 24) if over_life_count else b""
        if over_life_raw is None:
            raise EOFError("missing particle over-life values")
        values = struct.unpack("<" + "f" * over_life_count * 6, over_life_raw) if over_life_count else ()
        appearance = [values[index * 6:index * 6 + 6] for index in range(over_life_count)]
        if any(not all(math.isfinite(value) for value in sample)
               or not 0 <= sample[0] <= 16 or not -360 <= sample[1] <= 360
               or any(not 0 <= value <= 16 for value in sample[2:5])
               or not 0 <= sample[5] <= 1
               for sample in appearance):
            raise ValueError("invalid particle over-life values")
    params = request["params"]
    amount = float(params["amount"])
    time = int(request["timeNum"]) / int(request["timeDen"])
    seed = int(float(params["seed"]))
    particle_version = float(params.get("particle_system_version", 0))
    if not math.isfinite(particle_version) or particle_version not in (0.0, 1.0, 2.0):
        raise ValueError("unsupported particle system version")
    if baked_positions is not None and (mode != "particles" or particle_version not in (1, 2)):
        raise ValueError("brokered positions require the particle system")
    if particle_version == 2 and baked_positions is None:
        raise ValueError("version-two particles require host-brokered birth snapshots")
    if mode == "voronoi":
        scale, phase = max(float(params["scale"]), 1.0), time * float(params["speed"])
        output = bytearray(count * 16)
        for index, pixel in enumerate(source):
            x, y = index % width, index // width
            value = voronoi(x, y, scale, phase, seed)
            for channel in range(3):
                generated = value
                result = pixel[channel] * (1.0 - amount) + generated * pixel[3] * amount
                struct.pack_into("<f", output, index * 16 + channel * 4, result)
            struct.pack_into("<f", output, index * 16 + 12, pixel[3])
    elif mode == "particles" and particle_version in (1, 2):
        if sprite is not None and particle_version not in (1, 2):
            raise ValueError("particle sprite requires the particle system")
        output = system_particles(request, params, width, height, baked_positions, sprite, sprite_indices, appearance)
    elif mode == "particles":
        radius, speed = float(params["size"]), float(params["speed"])
        output_pixels = [[0.0, 0.0, 0.0, 0.0] for _ in source]
        for particle in range(int(math.floor(amount + 0.5))):
            cx = hash_value(particle, 0, seed) * width
            cy = (hash_value(particle, 1, seed) * height + time * speed) % height
            y_start = max(0, math.floor(cy - radius))
            y_end = min(height, math.ceil(cy + radius + 1.0))
            x_start = max(0, math.floor(cx - radius))
            x_end = min(width, math.ceil(cx + radius + 1.0))
            for y in range(y_start, y_end):
                for x in range(x_start, x_end):
                    index = y * width + x
                    alpha = max(0.0, min(1.0, radius + 0.5 - math.hypot(x + 0.5 - cx, y + 0.5 - cy))) * source[index][3]
                    output_pixels[index] = [alpha + channel * (1.0 - alpha) for channel in output_pixels[index]]
        output = bytearray(count * 16)
        for index, pixel in enumerate(output_pixels):
            struct.pack_into("<4f", output, index * 16, *pixel)
    else:
        raise ValueError("unsupported generator mode")
    send({"protocol": PROTOCOL, "ok": True}, output)
    return True


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in ("voronoi", "particles"):
        raise SystemExit("expected voronoi or particles worker mode")
    try:
        while process_one(sys.argv[1]):
            pass
        return 0
    except Exception as error:
        send({"protocol": PROTOCOL, "ok": False, "error": {"code": "GENERATOR_FAILED", "message": str(error)}})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
