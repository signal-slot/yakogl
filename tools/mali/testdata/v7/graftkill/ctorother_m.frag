precision mediump float;
varying vec4 v;
uniform vec3 w;
uniform float s;
float g;
float other;
float elsewhere(float x) { other = x; return x * s; }
void main() {
    g = v.x;
    float a = g * 2.0;
    mat2 r = mat2(a, elsewhere(v.y), v.z, v.w);
    gl_FragColor = vec4(r * v.xy, r[1].y, g + other);
}
