precision mediump float;
bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }
varying vec3 in0;
uniform float ref_out0;
float out0;


struct Pos { float a, b, c; };

float func (Pos p)
{
    return -(p.a + p.b + p.c);
}

void main()
{
    Pos p = Pos(in0.x, in0.y, in0.z);
    out0 = func(p);
    bool RES = isOk(out0, ref_out0, 0.05);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
