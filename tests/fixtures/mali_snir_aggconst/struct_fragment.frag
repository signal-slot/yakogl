precision highp float;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
uniform float ref_out0;
float out0;


struct S
{
    vec4 a;
    int  b;
};

void main()
{
    const S s = S(vec4(1.5), 123);
    out0 = length(s.a.xy)*float(s.b);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
