precision highp float;
varying highp vec4 v;
uniform mat3 m;
void main() {
    vec3 t = v.xyz * m;
    gl_FragColor = vec4((0.5 > 0.25 ? t : v.xyz) * 2.0, 1.0);
}
