precision mediump float;
varying vec4 v;
uniform bool on;
uniform bool off;
void main() {
    float a = sqrt(float(on == true) + v.x);
    float b = exp2(float(off == true) * v.y);
    gl_FragColor = vec4(a, b, v.zw);
}
