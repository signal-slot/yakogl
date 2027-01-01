precision mediump float; uniform sampler2D m0; uniform sampler2D m1; uniform mediump float u;
varying vec3 vn; varying vec4 vp; varying vec4 mc;
void main() {
    vec3 e = normalize(-vp.xyz); vec3 nn = normalize(vn);
    vec3 r = refract(e, nn, 1.2);
    gl_FragColor = texture2D(m0, max(r.st, 0.0)) + texture2D(m1, vp.xy * 0.5 + 0.5);
}
