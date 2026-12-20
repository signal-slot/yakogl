precision mediump float;
varying vec4 x;
void main(void)
{
    vec3 v = x.xyz * 3.0;
    vec3 f = v - floor(v);
    vec3 e = step(f.yzx, f.xyz);
    vec3 o = 1.0 - e;
    vec3 lo = min(e, o.zxy);
    vec3 hi = max(e, o.zxy);
    gl_FragColor = x.w + vec4(0.0, lo.z, hi.z, 1.0);
}
