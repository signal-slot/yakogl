precision highp float;
attribute highp vec4 dEQP_Position;
varying float out0;


struct S
{
    vec4 a;
    int  b;
};

void main()
{
    const S s = S(vec4(1.5), 123);
    out0 = length(s.a.xy)*float(s.b);
    gl_Position = dEQP_Position;

}
