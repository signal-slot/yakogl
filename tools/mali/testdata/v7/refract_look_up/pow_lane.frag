precision mediump float; uniform sampler2D m0; uniform sampler2D m1; uniform mediump float u;
varying vec3 vn; varying vec4 vp; varying vec4 mc;
void main() {
    vec3 e = normalize(-vp.xyz); vec3 nn = normalize(vn);
    vec3 r = refract(e, nn, 1.2);
    float h = pow(nn.x, 50.0);
    gl_FragColor = vec4(0.75) * h + texture2D(m0, r.st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5);
}
