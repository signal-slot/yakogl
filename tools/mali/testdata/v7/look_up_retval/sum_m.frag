precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform mat4 m;
uniform mat3 m3;
uniform float f;
uniform sampler2D s;
vec4 g(vec4 p) {
    return normalize(m * p);
}
void main() {
    gl_FragColor = vec4(texture2DProj(s, abs(normalize(m * v.yyzx)) + 0.5).xy, 0.0, 1.0);
}
