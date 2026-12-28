attribute mediump vec4 a;
uniform mediump vec4 u;
varying mediump vec3 c;
void main() {
    c = mat3(vec3(u.x, a.y, 0.0), u.xyz, a.xyz) * a.yzw;
    gl_Position = a;
}
