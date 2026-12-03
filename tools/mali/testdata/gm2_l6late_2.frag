precision mediump float;
varying vec4 vp;
varying vec3 vn;
void main()
{
    vec3 e = normalize(-vp.xyz);
    vec3 l = normalize(vec3(0.0, 1.0, 0.0) - vp.xyz / vp.w);
    vec3 n = normalize(vn);
    vec3 r = reflect(-l, n);
    float s = pow(max(0.0, dot(r, e)), 100.0);
    float d = max(0.0, dot(l, n));
    gl_FragColor = vec4(0.8, 0.8, 0.8, 1.0) * s + vec4(0.02, 0.02, 0.02, 1.0) + vec4(0.0, 0.0, 0.8, 1.0) * d;
}
