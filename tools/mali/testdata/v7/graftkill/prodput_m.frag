precision mediump float;
varying vec4 v;
uniform mat3 m;
uniform vec3 w;
uniform float s;
float g;
float put(float x) { g = x; return x * s; }
void main() {
    g = v.x;
    vec3 n = g * w;
    gl_FragColor = vec4(m * n, put(v.y)) * g;
}
