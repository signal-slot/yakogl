
#if ( 0 || 4 && 0 )
#define VAL 0.0
#else
#define VAL 1.0
#endif
       precision mediump float;
       attribute highp vec4 dEQP_Position;
varying float out0;

       void main()
       {
           out0 = VAL;
           gl_Position = dEQP_Position;

       }
   