precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
void main() {
float t = v.x * h.y;
vec3 s = vec3(t) * vec3(t);
s.z = step(t, t) * (s.x * v.x);
gl_FragColor = vec4(m2 * reflect(vec2(0.3), s.zz) + refract(min(vec2(t), vec2(t)), normalize(v.xy), h.w), 0.0, 1.0);
}
