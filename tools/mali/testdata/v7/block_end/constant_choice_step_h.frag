precision highp float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
void main() {
vec3 t = v.wwx * v.xyw;
float s = v.z * u.y;
gl_FragColor = vec4((clamp(vec2(s), vec2(-0.7), vec2(0.9)) + (0.6 > 0.1 ? t.zz : h.xw)) * step(h.wx * t.xz, v.zz * v.ww), 0.0, 1.0);
}
