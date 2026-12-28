precision mediump float;
varying vec4 a;
uniform vec4 u;
void main() {
    mat3 r = mat3(vec3(u.x, a.y, a.z), u.xyz, a.xyz);
    gl_FragColor = vec4(r * a.yzw, 1.0);
}
