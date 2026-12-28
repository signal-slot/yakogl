precision mediump float;
varying vec4 v;
uniform int n;
void main() {
    float a = sin(v.x * float(n + 2));
    float b = max(float(n - 2), v.y);
    gl_FragColor = vec4(a, b, float(n / 2), 1.0);
}
