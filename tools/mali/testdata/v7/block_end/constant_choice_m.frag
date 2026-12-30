precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
void main() {
vec3 t = v.zwz * 0.9;
float s = t.z * h.w;
gl_FragColor = vec4(dot(t.zy, h.zw) * (v.x / (abs(u.y) + 0.5)), min(t, vec3(s)) + (0.3 > 0.1 ? v.yyz : h.xyz));
}
