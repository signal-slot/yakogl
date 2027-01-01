precision mediump float; uniform sampler2D m0; uniform sampler2D m1; uniform mediump float u;
varying vec3 vn; varying vec4 vp; varying vec4 mc;
void main() {
    vec3 r = refract(normalize(-vp.xyz), normalize(vn), 1.2);
    gl_FragColor = texture2D(m0, r.st * 0.5 + 0.5) + texture2D(m1, vp.xy * 0.5 + 0.5) * normalize(vn).x;
}
