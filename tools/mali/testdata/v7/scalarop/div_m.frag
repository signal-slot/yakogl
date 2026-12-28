precision mediump float;
varying vec4 v;
uniform float k;
void main() {
    vec3 a = v.xyz * (k / v.w);
    vec3 b = a * 0.25;
    gl_FragColor = vec4(b, b.x + b.y);
}
