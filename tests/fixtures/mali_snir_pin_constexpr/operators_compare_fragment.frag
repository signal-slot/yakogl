precision highp int;
bool isOk (bool a, bool b)   { return (a == b); }
uniform bool ref_out0;
bool out0;


void main()
{
    const bool a = (false == false) && (true != false) && (1 < 2) && (3 <= 3) && ((1 > 1) != (1 >= 1));
    out0 = a;
    bool RES = isOk(out0, ref_out0);
gl_FragColor = vec4(RES, RES, RES, 1.0);

}
