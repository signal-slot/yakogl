precision mediump float;
varying vec4 v;
uniform vec3 w;
float f(float x) { return x * x + 1.0; }
void main() {
    float n = v.x * 2.0;
    gl_FragColor = vec4(n, f(v.y), f(n + w.x), 1.0);
}
