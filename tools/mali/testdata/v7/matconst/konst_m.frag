precision mediump float;
varying vec4 v;
void main() {
    const mat2 m = mat2(cos(0.5), sin(0.5), -sin(0.5), cos(0.5));
    gl_FragColor = vec4(m * v.xy, v.zw);
}
