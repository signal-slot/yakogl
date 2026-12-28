#version 300 es
// uint locals: assigned, written by lanes, compound assignment, an if
precision highp float;
in highp vec4 v_v;
out vec4 o_color;
void main() {
    highp uvec4 u = uvec4(v_v);
    highp uvec2 w = u.xy;
    w.y = u.z + 3u;
    w *= 5u;
    mediump uint m = uint(v_v.w);
    if (w.x > u.w) {
        w.x -= u.y;
        m++;
    }
    u.zw = w >> 1u;
    o_color = vec4(u) + vec4(float(m));
}
