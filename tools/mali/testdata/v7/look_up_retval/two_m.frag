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
    gl_FragColor = texture2DProj(s, normalize(m * v) + normalize(m * u));
}
