precision mediump float;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
varying vec3 in0;
uniform float ref_out0;
float out0;


struct Pos { float a, b, c; };

Pos func (Pos p)
{
    return Pos(-p.a, -p.b, -p.c);
}

void main()
{
    Pos p = Pos(in0.x, in0.y, in0.z);
    p = func(p);
    out0 = p.a + p.b + p.c;
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
