precision mediump float;
varying vec4 v;
const vec2 g = mat2(cos(0.5), sin(0.5), -sin(0.5), cos(0.5)) * vec2(1.0, 2.0);
void main() {
    const vec2 k = mat2(cos(0.25), sin(0.25), -sin(0.25), cos(0.25)) * vec2(1.0, 2.0);
    gl_FragColor = vec4(v.xy * k, v.zw * g);
}
