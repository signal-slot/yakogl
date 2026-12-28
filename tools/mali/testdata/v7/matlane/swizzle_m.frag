precision mediump float;
varying vec4 v;
uniform vec4 u;
void main() {
    mat2 m = mat2(v.yx, u.wz);
    mat2 k = mat2(-v.x, u.y, 1.0, v.z);
    gl_FragColor = vec4(m * v.xy, k * v.zw);
}
