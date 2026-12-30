precision mediump float;
varying vec4 v;

void main() {
    const vec2 k = mat2(cos(0.5), 0.6, -0.6, 0.8)[0];
    const vec2 d = mat2(2.0) * vec2(1.0, 2.0);
    gl_FragColor = vec4(v.xy * k, v.zw * d);
}
