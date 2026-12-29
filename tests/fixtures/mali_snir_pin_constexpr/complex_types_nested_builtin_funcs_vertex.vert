precision highp float;
attribute highp vec4 dEQP_Position;
varying float out0;


void main()
{
    const float a = sqrt( atan(sin(1.5)/cos(1.5)) /*1.5*/ * log2(exp2(log(exp(6.2) + 0.1)) + 0.1) /*~6.2*/);
    out0 = a;
    gl_Position = dEQP_Position;

}
