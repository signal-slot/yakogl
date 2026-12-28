precision mediump float;
varying vec4 v;
uniform vec4 u;
void main() {
    mat2 m = mat2(v.xyz * u.x + u.yzw, v.w * v.x);
    gl_FragColor = vec4(m * v.xy, m * u.zw);
}
