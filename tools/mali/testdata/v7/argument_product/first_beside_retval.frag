precision highp float;
varying highp vec4 v;
varying highp vec4 w;
uniform vec4 u;
uniform highp vec4 h;
uniform int n;
uniform bool q;
uniform mat2 m2;
uniform mat3 m3;
uniform mat4 m4;
uniform float x[3];
uniform vec3 y[3];
void main() {
vec3 t = h.zxx * v.xzx;
gl_FragColor = vec4(length(clamp(v.zy, vec2(-0.7), vec2(0.9))) * distance(normalize(t), vec3(v.x, v.yx)));
}
