precision mediump float;
varying vec4 x;
vec4 perm(highp vec4 s)
{
    return mod((s * 34.0 + 1.0) * s, 289.0);
}
void main(void)
{
    vec3 v = x.xyz * 3.0;
    vec3 i = floor(v + dot(v, vec3(0.33333)));
    vec3 x0 = v - i + dot(i, vec3(0.16667));
    vec3 g = step(x0.yzx, x0.xyz);
    vec3 l = 1.0 - g;
    vec3 i1 = min(g, l.zxy);
    vec3 i2 = max(g, l.zxy);
    vec3 x1 = x0 - i1 + 0.16667;
    vec3 x2 = x0 - i2 + 0.33333;
    vec3 x3 = x0 - 0.5;
    i = mod(i, 289.0);
    vec4 p = perm(perm(perm(i.z + vec4(0.0, i1.z, i2.z, 1.0))
        + i.y + vec4(0.0, i1.y, i2.y, 1.0))
        + i.x + vec4(0.0, i1.x, i2.x, 1.0));
    vec4 j = p - 49.0 * floor(p * 0.142857 * 0.142857);
    vec4 x_ = floor(j * 0.142857);
    vec4 y_ = floor(j - 7.0 * x_);
    vec4 gx = x_ * 0.285714 - 0.5;
    vec4 gy = y_ * 0.285714 - 0.5;
    vec4 h = 1.0 - abs(gx) - abs(gy);
    vec4 b0 = vec4(gx.xy, gy.xy);
    vec4 s0 = floor(b0) * 2.0 + 1.0;
    vec4 sh = -step(h, vec4(0.0));
    vec4 a0 = b0.xzyw + s0.xzyw * sh.xxyy;
    vec3 p0 = vec3(a0.xy, h.x);
    vec3 p1 = vec3(a0.zw, h.y);
    vec4 m = max(0.6 - vec4(dot(x0, x0), dot(x1, x1), dot(x2, x2), dot(x3, x3)), 0.0);
    m = m * m;
    float n = 42.0 * dot(m * m, vec4(dot(p0, x0), dot(p1, x1), dot(p0, x2), dot(p1, x3)));
    gl_FragColor = vec4(vec3(abs(n)), 1.0);
}
